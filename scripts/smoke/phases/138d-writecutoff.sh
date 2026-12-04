#!/usr/bin/env bash
# Phase 138d — a write the output cap cuts off never runs: its cell goes with its round, and the model hears why

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# docs/llm/unfinished-replies.md *A call cut off part-way*. A provider stops a
# reply at its output-token cap, and a `write` is the call most often still
# being written then. One stub speaks both wires the cut looks different on:
#   - the Responses API drops a call the cap cut off, since it delivers a
#     call only whole. The cut write's streaming cell must go when its round
#     ends — it used to stay, frozen, and the model's next write folded into
#     it, the new file streaming unseen under the old one's head
#     (docs/tools/write-streaming.md) — and the continuation must tell the model
#     the call never ran, not to "continue directly from where it stopped",
#     which a model halfway through a file read as "paste the rest";
#   - Chat Completions keeps the cut call, its arguments half a JSON object:
#     it must resolve red as cut off, never run, the model reading why
#     instead of an `EOF while parsing` error.

CW_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
CW_LOG="$SMOKE_TMP/cutoff138d.log"
python3 - "$CW_PORT" "$CW_LOG" <<'PY' &
import json, sys, time
from http.server import BaseHTTPRequestHandler, HTTPServer

port, log = int(sys.argv[1]), sys.argv[2]
old = "".join("old %02d = %d\n" % (i, i) for i in range(1, 13))
new = "".join("new %02d = %d\n" % (i, i * i) for i in range(1, 7))
# The cut writes: stopped inside their content, the Responses one written
# content first so its path never arrives, the Chat one path first.
whole = json.dumps({"content": old, "file_path": "never.py"})
resp_cut = whole[: len(json.dumps({"content": old})) - 30]
chat_whole = json.dumps({"file_path": "cut.py", "content": old})
chat_cut = chat_whole[: len(chat_whole) - 30]
late = json.dumps({"file_path": "late.py", "content": new})

def note(line):
    with open(log, "a", encoding="utf-8") as f:
        f.write(line + "\n")

class Stub(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        body = b'{"object":"list","data":[{"id":"stub-model"}]}'
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def stream(self):
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.send_header("connection", "close")
        self.end_headers()

    def send(self, obj):
        self.wfile.write(("data: %s\n\n" % json.dumps(obj)).encode())
        self.wfile.flush()

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)).decode())
        self.stream()
        if self.path.endswith("/responses"):
            self.answer_responses(json.dumps(body.get("input", [])))
        else:
            self.answer_chat(body.get("messages", []))
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def answer_responses(self, history):
        args = lambda delta: {"type": "response.function_call_arguments.delta", "output_index": 1, "delta": delta}
        if "function_call_output" in history:
            note("resp: the new write's result came back")
            self.send({"type": "response.output_text.delta", "output_index": 0, "delta": "Done."})
            self.send({"type": "response.completed", "response": {"status": "completed"}})
            return
        if "Your last response was cut off" in history:
            note("resp continuation names the call: %s" % ("while you were writing a `write` call" in history))
            note("resp continuation says carry on: %s" % ("Continue directly from where it stopped" in history))
            # The model's next write, path first, slowly enough to watch.
            self.send({"type": "response.output_item.added", "output_index": 1,
                       "item": {"type": "function_call", "call_id": "call_late", "name": "write", "arguments": ""}})
            for at in range(0, len(late), 6):
                self.send(args(late[at:at + 6]))
                time.sleep(0.05)
            self.send({"type": "response.output_item.done", "output_index": 1,
                       "item": {"type": "function_call", "call_id": "call_late", "name": "write", "arguments": late}})
            self.send({"type": "response.completed", "response": {"status": "completed"}})
            return
        note("resp: cutting the first write")
        self.send({"type": "response.output_text.delta", "output_index": 0, "delta": "Writing it now.\n\n"})
        self.send({"type": "response.output_item.added", "output_index": 1,
                   "item": {"type": "function_call", "call_id": "call_cut", "name": "write", "arguments": ""}})
        for at in range(0, len(resp_cut), 6):
            self.send(args(resp_cut[at:at + 6]))
            time.sleep(0.03)
        # The cap: no `output_item.done` for the call, the response incomplete.
        self.send({"type": "response.incomplete", "response": {"status": "incomplete",
                   "incomplete_details": {"reason": "max_output_tokens"}}})

    def answer_chat(self, messages):
        delta = lambda d, reason=None: {"choices": [{"delta": d, "finish_reason": reason}]}
        if messages[-1].get("role") == "tool":
            note("chat tool result: %s" % messages[-1].get("content"))
            self.send(delta({"content": "Done."}))
            self.send(delta({}, "stop"))
            return
        self.send(delta({"content": "Writing it now.\n\n"}))
        call = {"index": 0, "id": "call_chat", "type": "function", "function": {"name": "write", "arguments": ""}}
        self.send(delta({"tool_calls": [call]}))
        for at in range(0, len(chat_cut), 6):
            self.send(delta({"tool_calls": [{"index": 0, "function": {"arguments": chat_cut[at:at + 6]}}]}))
            time.sleep(0.02)
        # The cap, with the call's arguments half an object.
        self.send(delta({}, "length"))

    def log_message(self, *_args):
        pass

HTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
CW_STUB=$!
smoke_on_exit kill "$CW_STUB"
CW_PROVIDERS="$SMOKE_TMP/providers138d.toml"
cat >"$CW_PROVIDERS" <<TOML
[providers.stubchat]
name = "Stub Chat"

[providers.stubchat.kwargs]
api_base = "http://127.0.0.1:$CW_PORT/v1"

[providers.stubresp]
name = "Stub Responses"
wire_api = "responses"

[providers.stubresp.kwargs]
api_base = "http://127.0.0.1:$CW_PORT/r"
TOML
CW_ENV="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PERMISSIONS=0 ALTER_ZERO_PROVIDERS_FILE=$CW_PROVIDERS ALTER_ZERO_MODEL=stub-model STUBCHAT_API_KEY=stand-in STUBRESP_API_KEY=stand-in"

# --- the Responses API: the cut call is dropped ---
WORK_R="$(work_dir cutresponses)"
S138DR="${S}_cutresponses"
launch -c "$WORK_R" "$S138DR" 100 40 "$CW_ENV ALTER_ZERO_PROVIDER=stubresp $BIN_ABS"
submit "$S138DR" "smoke138d write the table"
# Sample the screen until the turn settles: whether the model's next write
# ever streamed in a cell of its own, under its own path, and whether the cut
# write's lines ever showed under it.
CW_SAMPLES="$SMOKE_TMP/samples138d.tsv"
python3 - "$SMOKE_TMUX_SOCKET" "$S138DR" "$CW_SAMPLES" <<'PY'
import subprocess, sys, time

sock, target, out = sys.argv[1:]
end = time.time() + 40
with open(out, "w", encoding="utf-8") as f:
    while time.time() < end:
        rows = subprocess.run(["tmux", "-S", sock, "-f", "/dev/null", "capture-pane", "-t", target, "-p"],
                              capture_output=True, encoding="utf-8", errors="replace").stdout.split("\n")
        if any(row.strip() == "● Done." for row in rows):
            break
        for i, row in enumerate(rows):
            if "Write(late.py)" not in row:
                continue
            cell = []
            for below in rows[i + 1:]:
                if not below.strip():
                    break
                cell.append(below.strip())
            corner = cell[0] if cell else ""
            stale = any(" old " in " " + line for line in cell[1:])
            f.write(f"{corner}\t{stale}\n")
        time.sleep(0.02)
PY
resp="$(wait_settled 30 "$S138DR" -S -80 -- -F "Done.")" || fail "the Responses turn never settled"
dump "the Responses turn" "$resp"
expect_has "$resp" -F "Wrote 6 lines to late.py" "the model's next write never ran"
expect_lacks "$resp" -F "never.py" "the cut write named a file it never had"
[ -f "$WORK_R/late.py" ] || fail "late.py was not written"
[ -e "$WORK_R/never.py" ] && fail "the cut write wrote a file"
cw_live() { awk -F'\t' '$1 ~ /^⎿  Writing/' "$CW_SAMPLES" | wc -l | tr -d ' '; }
cw_stale() { awk -F'\t' '$2 == "True"' "$CW_SAMPLES" | wc -l | tr -d ' '; }
note "$(cw_live) samples of the next write streaming in its own cell, $(cw_stale) with the cut write's lines under it"
[ "$(cw_live)" -ge 3 ] || fail "the next write never streamed in a cell of its own: it folded into the cut one"
expect_eq "$(cw_stale)" "0" "the cut write's lines showed under the next write's header"
cw_log="$(cat "$CW_LOG" 2>/dev/null)"
dump "the stub's log" "$cw_log"
expect_has "$cw_log" -F "resp continuation names the call: True" "the continuation did not say a write was cut off"
expect_has "$cw_log" -F "resp continuation says carry on: False" "the continuation still asked to carry on from where the reply stopped"

# --- Chat Completions: the cut call is kept, half an object ---
WORK_C="$(work_dir cutchat)"
S138DC="${S}_cutchat"
launch -c "$WORK_C" "$S138DC" 100 40 "$CW_ENV ALTER_ZERO_PROVIDER=stubchat $BIN_ABS"
submit "$S138DC" "smoke138d write it on chat"
chat="$(wait_settled 30 "$S138DC" -S -80 -- -F "Done.")" || fail "the Chat Completions turn never settled"
dump "the Chat Completions turn" "$chat"
expect_has "$chat" -F "Write(cut.py)" "the cut call's cell did not name its file"
expect_has "$chat" -F "Cut off at the output token limit · never ran" "the cut call did not resolve as cut off"
expect_lacks "$chat" -F "EOF while parsing" "the cut call ran and failed to parse"
[ -e "$WORK_C/cut.py" ] && fail "the cut call wrote a file"
cw_log="$(cat "$CW_LOG" 2>/dev/null)"
expect_has "$cw_log" -F "chat tool result: This \`write\` call was cut off at the output token limit" \
	"the model did not read that its write was cut off"

smoke_finish
