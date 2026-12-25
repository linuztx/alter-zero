#!/usr/bin/env bash
# Phase 204 — an MCP server's prompts are slash commands
#
# A stdio server offers three prompts and a stub provider answers, so what
# the model is sent is read off the request itself. The server holds back a
# prompt's text until the phase opens a gate, which is how the loading row
# and Esc are seen without a sleep. See docs/extensions/mcp-prompts.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

session="${S}_prompts"
work="$(work_dir)"
gate="$SMOKE_TMP/gate"
cat >"$SMOKE_TMP/server.py" <<'PY'
import json, os, sys, time

PROMPTS = [
    {"name": "overview", "description": "Say what the notes are about"},
    {"name": "review", "description": "Review one note",
     "arguments": [{"name": "path", "description": "The note to read", "required": True},
                   {"name": "focus", "description": "What to look at first"}]},
    {"name": "locked", "description": "Read the locked notes"},
]

def send(message):
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    rid, method, params = message["id"], message["method"], message.get("params") or {}
    if method == "server/discover":
        result = {"supportedVersions": ["2026-07-28"], "capabilities": {"prompts": {}},
                  "ttlMs": 60000, "cacheScope": "public",
                  "_meta": {"io.modelcontextprotocol/serverInfo": {"name": "notes", "version": "1"}}}
    elif method == "prompts/list":
        result = {"prompts": PROMPTS, "ttlMs": 60000, "cacheScope": "public"}
    elif method == "prompts/get":
        while not os.path.exists(sys.argv[1]):
            time.sleep(0.02)
        if params["name"] == "locked":
            send({"id": rid, "error": {"code": -32603, "message": "The notes are locked"}})
            continue
        text = "Read every note.\nSay what they are about."
        if params["name"] == "review":
            text = "Review {path}. Look at {focus} first.".format(**params["arguments"])
        result = {"messages": [{"role": "user", "content": {"type": "text", "text": text}}]}
    else:
        send({"id": rid, "error": {"code": -32601, "message": "Method not found"}})
        continue
    send({"id": rid, "result": {"resultType": "complete", **result}})
PY
cat >"$SMOKE_CFG/mcp.json" <<EOF
{"mcpServers": {"notes": {"command": "python3", "args": ["$SMOKE_TMP/server.py", "$gate"]}}}
EOF
mkdir -p "$SMOKE_SKILLS/tidy"
printf -- '---\nname: tidy\ndescription: Tidy the notes\n---\nThe tidy steps.\n' >"$SMOKE_SKILLS/tidy/SKILL.md"
# Each request's last message lands in a file of its own, without the
# reminder the conversation opens on, and its answer says which one it is.
python3 - "$SMOKE_TMP" <<'PY' &
import json, pathlib, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

root = pathlib.Path(sys.argv[1])
requests = 0

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        self.answer(b'{"object":"list","data":[{"id":"stub-model"}]}', "application/json")

    def do_POST(self):
        global requests
        requests += 1
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        asked = body["messages"][-1]["content"].split("</system-reminder>\n\n")[-1]
        (root / f"request-{requests}").write_text(asked)
        frames = [{"choices": [{"delta": {"content": f"Answer {requests}"}}]},
                  {"choices": [{"delta": {}, "finish_reason": "stop"}]}]
        data = "".join("data: %s\n\n" % json.dumps(frame) for frame in frames)
        self.answer((data + "data: [DONE]\n\n").encode(), "text/event-stream")

    def answer(self, data, kind):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass

server = HTTPServer(("127.0.0.1", 0), Stub)
(root / "port").write_text(str(server.server_port))
server.serve_forever()
PY
smoke_on_exit kill "$!"
wait_file 5 "$SMOKE_TMP/port" -E '^[0-9]+$' || { fail "the provider did not start"; exit 1; }
cat >"$SMOKE_TMP/providers.toml" <<EOF
[providers.stub]
name = "Stub"
[providers.stub.kwargs]
api_base = "http://127.0.0.1:$(cat "$SMOKE_TMP/port")/v1"
EOF
app="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in $BIN_ABS"
launch -c "$work" "$session" 90 30 "$app"

# Every prompt is a row under its server's name. A command typed before the
# server has connected finds none yet, so the rows arrive on an open palette.
type_text "$session" /note
palette="$(wait_pane 10 "$session" -E '^  /notes:locked +\[MCP\] ')" || fail "the palette never listed the prompts"
dump "the server's prompts in the palette" "$palette"
expect_has "$palette" -E '^→ /notes:overview +\[MCP\] Say what the notes are about$' "the first prompt is not highlighted"
expect_has "$palette" -E '^  /notes:review +\[MCP\] Review one note$' "a prompt's row is missing"
expect_has "$palette" -F "(1/3)" "the palette miscounts the prompts"

# Enter sends the command and asks the server for its text; Esc before that
# arrives takes the command back.
keys "$session" Enter
loading="$(wait_pane 5 "$session" -F "Loading prompt from Notes…")" || fail "nothing says the prompt is loading"
dump "while the prompt loads" "$loading"
expect_has "$loading" -E '^❯ /notes:overview$' "the command is not the user's message"
expect_has "$loading" -F "esc to interrupt" "the turn did not start"
keys "$session" Escape
undone="$(wait_pane 5 "$session" -E '^→ /notes:overview +\[MCP\] ')" || fail "Esc did not give the command back"
dump "Esc while it loads" "$undone"
expect_eq "$(grep -c '^❯' <<<"$undone")" 1 "the command stayed in the conversation too"
expect_lacks "$undone" -F "Loading prompt" "Esc left the prompt loading"

# The late answer to the request Esc cancelled is nobody's; the second run
# gets its own, and the model reads the command and the text as one message.
touch "$gate"
keys "$session" Enter
answered="$(wait_settled 10 "$session" -F "Answer 1")" || fail "the prompt never reached the model"
dump "the prompt, answered" "$answered"
expect_has "$answered" -F "Loaded prompt · 2 lines (ctrl+o to expand)" "the text has no row"
expect_lacks "$answered" -F "Read every note." "the text itself is in the conversation"
expect_eq "$(cat "$SMOKE_TMP/request-1")" '/notes:overview

<mcp_prompt server="notes" name="overview">
Read every note.
Say what they are about.
</mcp_prompt>' "the model read something else"

# Under the commands and the skills, the tag is where a skill's is: ↑ on a bare
# / goes to the last row, a prompt's, with the skill's still in view.
type_text "$session" /
keys "$session" Up
mixed="$(wait_pane 5 "$session" -E '^→ /notes:locked +\[MCP\] ')" || fail "the prompts are not the last rows"
dump "the prompts under the skills" "$mixed"
expect_has "$mixed" -E '^  /tidy {20}\[Skill\] Tidy the notes$' "the skill's row moved"
expect_has "$mixed" -E '^→ /notes:locked {12}\[MCP\] Read the locked notes$' "the prompt's tag is not in the skill's column"

# One that needs an argument is written into the box, and says what it needs.
type_text "$session" review
wait_for 5 "$session" -E '^→ /notes:review +\[MCP\] ' || fail "a prompt's own name does not find it"
keys "$session" Enter
band="$(wait_pane 5 "$session" -E '^→ path +required · The note to read$')" || fail "the arguments are not named"
dump "the arguments" "$band"
expect_has "$band" -E '^  focus +optional · What to look at first$' "the second argument is not named"
# ↓ goes to the next one and names it in the box, where a value is asked for
# before anything is sent; ↑ takes the name out again.
keys "$session" Down
named="$(wait_pane 5 "$session" -E '^→ focus +optional')" || fail "↓ does not reach the second argument"
dump "↓ in the arguments" "$named"
expect_has "$named" -E '^❯ /notes:review focus=$' "the argument ↓ went to is not named in the box"
keys "$session" Enter
wait_for 5 "$session" -F "Missing value: focus" || fail "a name with no value was sent"
keys "$session" Up
first="$(wait_pane 5 "$session" -E '^→ path ')" || fail "↑ does not go back to the first argument"
expect_has "$first" -E '^❯ /notes:review *$' "the empty name stayed in the box"
keys "$session" Enter
wait_for 5 "$session" -F "Missing argument: path" || fail "a missing argument went unsaid"
type_text "$session" "todo.md the dates"
wait_for 5 "$session" -E '^→ focus ' || fail "the band does not follow the caret"
sleep "$SMOKE_TYPE_SETTLE"
keys "$session" Enter
given="$(wait_settled 10 "$session" -F "Answer 2")" || fail "the prompt with arguments never reached the model"
expect_lacks "$given" -F "Missing argument" "the toast still asks for an argument that was given"
expect_file_has "$SMOKE_TMP/request-2" -Fx "Review todo.md. Look at the dates first." "the arguments did not fill the prompt"

# A prompt the server refuses never reaches the model.
type_text "$session" /locked
wait_for 5 "$session" -E '^→ /notes:locked +\[MCP\] ' || fail "the third prompt is missing"
keys "$session" Enter
refused="$(wait_pane 10 "$session" -F "Failed to load /notes:locked: The notes are locked")" || fail "the server's refusal went unsaid"
dump "a prompt that failed" "$refused"
expect_has "$refused" -E '^❯ /notes:locked$' "the command did not come back to the box"
expect_lacks "$refused" -F "esc to interrupt" "the turn is still running"
[ ! -e "$SMOKE_TMP/request-3" ] || fail "the model was asked about a prompt that never loaded"

# The row expands, survives a rebuild, and comes back with the conversation.
keys "$session" C-o
whole="$(wait_pane 5 "$session" -F "● /notes:review (MCP)")" || fail "Ctrl+O does not name the prompt"
dump "Ctrl+O" "$whole"
expect_has "$whole" -F "Say what they are about." "Ctrl+O does not show the text"
keys "$session" C-o
wait_for 5 "$session" -F "Failed to load" || fail "Ctrl+O did not close"
tmux resize-window -t "$session" -x 60 -y 30
wait_settled 5 "$session" -E '^─{60}$' >/dev/null
expect_eq "$(pane "$session" -S -200 | grep -c '^Loaded prompt · ')" 2 "a resize lost or repeated a loaded prompt"
tmux kill-session -t "$session"

resumed="${S}_resumed"
launch -c "$work" "$resumed" 90 30 "$app --continue"
back="$(wait_pane 5 "$resumed" -F "Loaded prompt · 2 lines (ctrl+o to expand)")" || fail "the resumed conversation lost its prompt"
dump "resumed" "$back"
type_text "$resumed" "and the rest"
sleep "$SMOKE_TYPE_SETTLE"
keys "$resumed" Enter
wait_for 10 "$resumed" -F "Answer 3" || fail "the resumed conversation did not go on"

# A skill's message sent while a prompt loads goes with that prompt's request,
# and starts its skill there (docs/input/slash-skills.md).
rm "$gate"
type_text "$resumed" "/notes:overview "
sleep "$SMOKE_TYPE_SETTLE"
keys "$resumed" Enter
wait_for 5 "$resumed" -F "Loading prompt from Notes…" || fail "the prompt did not load again"
type_text "$resumed" "/tidy the rest"
sleep "$SMOKE_TYPE_SETTLE"
keys "$resumed" Enter
touch "$gate"
both="$(wait_settled 10 "$resumed" -F "Answer 4")" || fail "the prompt and the skill never reached the model"
dump "a skill's message sent while a prompt loads" "$both"
expect_has "$both" -F "● Skill(tidy)" "the message started no skill"
expect_file_has "$SMOKE_TMP/request-4" -F "The tidy steps." "the skill's instructions are not in the prompt's request"

# A goal set while a prompt loads goes with that prompt's request, after its
# text. The session ends here: the goal would keep it working.
rm "$gate"
type_text "$resumed" "/notes:overview "
sleep "$SMOKE_TYPE_SETTLE"
keys "$resumed" Enter
wait_for 5 "$resumed" -F "Loading prompt from Notes…" || fail "the prompt did not start loading again"
type_text "$resumed" "/goal Tidy the notes"
sleep "$SMOKE_TYPE_SETTLE"
keys "$resumed" Enter
goal="$(wait_pane 5 "$resumed" -F "Goal set")" || fail "the goal was not set"
dump "a goal set while a prompt loads" "$goal"
touch "$gate"
wait_file 10 "$SMOKE_TMP/request-5" -F "</mcp_prompt>" || fail "the prompt did not go out after the goal"
tmux kill-session -t "$resumed"
expect_eq "$(sed '1,/^<\/mcp_prompt>$/d' "$SMOKE_TMP/request-5" | grep -c 'Tidy the notes')" 1 "the goal is not in the prompt's request"
