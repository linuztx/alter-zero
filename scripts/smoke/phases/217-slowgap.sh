#!/usr/bin/env bash
# Phase 217 — one blank row stands over the status line however long a step takes

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Phase 216 is a batch whose next call is up already. Here the turn waits on
# everything else, and the rows a settled cell gives back
# (docs/architecture/slow-stream.md *One blank row is all that stays*) stood
# over the status line for the whole of each wait. The stub model stops, until
# this phase lets it go on:
#   1. before its next step, behind a command whose output ran on screen: its
#      cell settled three rows shorter, and four blank rows stood under it;
#   2. in the middle of a reply, on blank lines inside a code block, which the
#      strip drew one by one over its own gap;
#   3. right after that block closes, when all of it is in scrollback and the
#      strip kept a row or two for nothing;
# and, in the default view, where a batch of commands is one cell that names
# them in turn,
#   4. under a short command behind one long enough to wrap, whose second row
#      stayed behind it.
S217="${S}_slowgap"
S217D="${S}_slowgroup"
RAW217="$SMOKE_TMP/slow.raw"
WORK="$(work_dir slow)"
python3 - "$SMOKE_TMP" "$WORK" <<'PY' &
import json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

root, work = Path(sys.argv[1]), Path(sys.argv[2])
streams = "echo replies; echo; for i in 1 2 3 4 5 6 7 8; do echo reply $i; sleep 0.1; done"
wraps = "sleep 0.4; echo " + " ".join(["a command as long as this one takes two rows"] * 2)
held = "until [ -e fourth ]; do sleep 0.05; done"


class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        data = b'{"data":[{"id":"stub-model"}]}'
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)))
        first = body["messages"][-1]["role"] == "user"
        asked = str(body["messages"][-1]["content"])
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        if first:
            self.calls([streams] if "one thing" in asked else [wraps, held])
            return
        if (work / "third").exists():  # the second session's only answer
            self.say("Both are back.")
        else:
            self.wait_for("first")
            self.say("The wait is this:\n\n```python\n", "def wait():\n", "    pass\n", "\n", "\n")
            self.wait_for("second")
            self.say("def again():\n", "    wait()\n", "```\n")
            self.wait_for("third")
            self.say("\nThat is all of it.")
        self.end("stop")

    def wait_for(self, name):
        (work / f"{name}.due").write_text("due\n")
        while not (work / name).exists():
            time.sleep(0.02)

    def calls(self, commands):
        self.delta({"tool_calls": [
            {"index": i, "id": f"call_217_{i}", "type": "function",
             "function": {"name": "bash", "arguments": json.dumps({"command": command})}}
            for i, command in enumerate(commands)]})
        self.end("tool_calls")

    def say(self, *lines):  # a line at a time, each drawn before the next
        for text in lines:
            self.delta({"content": text})
            time.sleep(0.08)

    def end(self, reason):
        self.delta({}, reason)
        self.wfile.write(b"data: [DONE]\n\n")

    def delta(self, delta, reason=None):
        frame = {"choices": [{"delta": delta, "finish_reason": reason}]}
        self.wfile.write(f"data: {json.dumps(frame)}\n\n".encode())
        self.wfile.flush()

    def log_message(self, *_args):
        pass


server = ThreadingHTTPServer(("127.0.0.1", 0), Stub)
(root / "port.new").write_text(str(server.server_port))
(root / "port.new").rename(root / "port")
server.serve_forever()
PY
smoke_on_exit "kill $! 2>/dev/null"
wait_file 10 "$SMOKE_TMP/port" . || fail "the stub never started"
cat >"$SMOKE_TMP/providers217.toml" <<EOF
[providers.stub]
name = "Stub"

[providers.stub.kwargs]
api_base = "http://127.0.0.1:$(cat "$SMOKE_TMP/port")/v1"
EOF
SLOW_ENV="NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PERMISSIONS=0 ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers217.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in"

# gap SESSION — the blank rows straight above its status line.
gap() {
	pane "$1" | awk '/esc to interrupt/ { print blank + 0; exit } { blank = /[^ ]/ ? 0 : blank + 1 }'
}
one_blank_row() { [ "$(gap "$1")" = 1 ]; }
# keeps_one_blank_row SESSION WHAT — the gap closes to its one row over a turn
# that is still waiting, and stays there.
keeps_one_blank_row() {
	poll 5 one_blank_row "$1"
	sleep 0.3
	dump "$2" "$(pane "$1")"
	expect_eq "$(gap "$1")" 1 "blank rows stand over the status line: $2"
}

launch -c "$WORK" "$S217" 87 50 "env $SLOW_ENV $BIN_ABS"
tmux pipe-pane -t "$S217" -o "cat > '$RAW217'"
submit "$S217" "do one thing and explain it"

# 1. The command is done and the model hasn't answered.
wait_for 20 "$S217" -F "ctrl+o to expand" || fail "the command never settled"
expect_file_has "$RAW217" -a -E '\+[0-9]+ lines? \([0-9]+s · wait 2m\)' "the command never tailed its output, so it gave nothing back"
keeps_one_blank_row "$S217" "the model takes its time after a command"

# 2 and 3. The reply goes no further than a blank line of its code, and then no
# further than the end of it.
touch "$WORK/first"
wait_file 10 "$WORK/second.due" due || fail "the stub never got to the code's blank lines"
wait_for 5 "$S217" -F "    pass" || fail "the code never arrived"
keeps_one_blank_row "$S217" "the reply stops on a blank line of its code"
touch "$WORK/second"
wait_file 10 "$WORK/third.due" due || fail "the stub never closed the code block"
wait_for 5 "$S217" -F "    wait()" || fail "the rest of the code never arrived"
keeps_one_blank_row "$S217" "the reply stops after its code block"
touch "$WORK/third"
settled="$(wait_settled 20 "$S217" -S - -- -E "^$SUMMARY_RE")" || fail "the first turn never settled"
expect_has "$settled" -F "That is all of it." "the reply's end is missing"

# 4. The long command is done, and the short one behind it runs.
launch -c "$WORK" "$S217D" 87 50 "env $SLOW_ENV ALTER_ZERO_VERBOSE=0 ALTER_ZERO_SHOW_THINKING=0 $BIN_ABS"
submit "$S217D" "do two more"
shown="$(wait_pane 20 "$S217D" -E '⎿  \$ sleep 0.4; echo a command')" || fail "the group never named its first command"
expect_has "$shown" -E '^ {5,}.*two rows *$' "the first command fits one row, so it gives nothing back"
wait_for 10 "$S217D" -E '⎿  \$ until ' || fail "the group never named its second command"
keeps_one_blank_row "$S217D" "a short command runs behind a long one"
touch "$WORK/fourth"
settled="$(wait_settled 20 "$S217D" -S - -- -E "^$SUMMARY_RE")" || fail "the second turn never settled"
expect_has "$settled" -F "Ran 2 shell commands" "the group's line is missing"
expect_has "$settled" -F "Both are back." "the reply is missing"
