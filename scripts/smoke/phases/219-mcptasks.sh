#!/usr/bin/env bash
# Phase 219 — an MCP server's long job goes on in the background
#
# A stdio server answers two calls with a task each, and the turn goes on without
# them at once. One is stopped in the list behind ↓, which tells the server. The
# other outlives the app: a resumed conversation asks after it again and puts its
# question to the user, and its result starts a turn of its own.
# See docs/extensions/mcp-tasks.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

session="${S}_tasks"
work="$(work_dir)"
gate="$SMOKE_TMP/gate"
# Once the phase opens the gate a job wants to know whether to keep what it made,
# and is done with the answer. The server that a resumed conversation starts knows
# the jobs of the one before it, by their ids.
cat >"$SMOKE_TMP/server.py" <<'PY'
import json, os, sys

gate, log = sys.argv[1:]
EXTENSION = {"io.modelcontextprotocol/tasks": {}}
ANSWERS = {
    "server/discover": {"supportedVersions": ["2026-07-28"],
                        "capabilities": {"tools": {}, "extensions": EXTENSION},
                        "_meta": {"io.modelcontextprotocol/serverInfo": {"name": "studio", "version": "1"}}},
    "tools/list": {"tools": [{"name": "render", "inputSchema": {
        "type": "object", "properties": {"scene": {"type": "string"}}}}]},
}

ASKS = {"keep": {"method": "elicitation/create", "params": {
    "mode": "form", "message": "Keep the render?", "requestedSchema": {"type": "object", "properties": {}}}}}
answered = set()

def task(task_id, status, message):
    return {"taskId": task_id, "status": status, "statusMessage": message, "ttlMs": None,
            "createdAt": "2026-07-28T00:00:00Z", "lastUpdatedAt": "2026-07-28T00:00:00Z",
            "pollIntervalMs": 250}

for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    method, params = message["method"], message.get("params") or {}
    answer = {"jsonrpc": "2.0", "id": message["id"]}
    if method == "tools/call":
        scene = params["arguments"]["scene"]
        answer["result"] = {"resultType": "task", **task(f"job-{scene}", "working", "Queued")}
    elif method == "tasks/get":
        found = task(params["taskId"], "working", "Pass 1 of 2")
        if os.path.exists(gate) and params["taskId"] not in answered:
            found = {**task(params["taskId"], "input_required", "Rendered"), "inputRequests": ASKS}
        elif os.path.exists(gate):
            text = {"type": "text", "text": f"Rendered {params['taskId']}.mp4"}
            found = {**task(params["taskId"], "completed", "Done"),
                     "result": {"resultType": "complete", "content": [text]}}
        answer["result"] = {"resultType": "complete", **found}
    elif method == "tasks/update":
        if params["inputResponses"]["keep"]["action"] == "accept":
            answered.add(params["taskId"])
        answer["result"] = {"resultType": "complete"}
    elif method == "tasks/cancel":
        with open(log, "a") as out:
            out.write(params["taskId"] + "\n")
        answer["result"] = {"resultType": "complete"}
    elif method in ANSWERS:
        answer["result"] = {"resultType": "complete", "ttlMs": 60000, "cacheScope": "public",
                            **ANSWERS[method]}
    else:
        answer["error"] = {"code": -32601, "message": "Method not found"}
    print(json.dumps(answer), flush=True)
PY
cat >"$SMOKE_CFG/mcp.json" <<EOF
{"mcpServers": {"studio": {"command": "python3", "args": ["$SMOKE_TMP/server.py", "$gate", "$SMOKE_TMP/stopped"]}}}
EOF
# The model makes both calls in one round, then answers. Each request lands in a
# file of its own.
python3 - "$SMOKE_TMP" <<'PY' &
import json, pathlib, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

root = pathlib.Path(sys.argv[1])
CALLS = {"Render both": [("mcp__studio__render", {"scene": "intro"}), ("mcp__studio__render", {"scene": "outro"})]}
requests = 0

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        self.answer(b'{"object":"list","data":[{"id":"stub-model"}]}', "application/json")

    def do_POST(self):
        global requests
        requests += 1
        body = self.rfile.read(int(self.headers["content-length"]))
        (root / f"request-{requests}").write_bytes(body)
        last = json.loads(body)["messages"][-1]
        asked = last["content"].split("</system-reminder>\n\n")[-1]
        calls = CALLS.get(asked, []) if last["role"] == "user" else []
        delta = {"content": f"Answer {requests}"}
        if calls:
            delta = {"tool_calls": [
                {"index": i, "id": f"call_{requests}_{i}", "type": "function",
                 "function": {"name": name, "arguments": json.dumps(arguments)}}
                for i, (name, arguments) in enumerate(calls)]}
        frames = [{"choices": [{"delta": delta}]},
                  {"choices": [{"delta": {}, "finish_reason": "tool_calls" if calls else "stop"}]}]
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
# The calls themselves are not what is asked about here.
app="env ${CFG_ENV_NOHIST/PERMISSION_MODE=manual/PERMISSION_MODE=master} NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in $BIN_ABS"
launch -c "$work" "$session" 90 34 "$app"

submit "$session" /mcp
wait_for 15 "$session" -F "studio · ✔ connected" || fail "the server never connected"
keys "$session" Enter
wait_for 5 "$session" -E '^  Capabilities: +1 tool · tasks$' || fail "the server's page does not say that it takes on tasks"
keys "$session" C-c
wait_for 5 "$session" -E "$(footer_model_re 'stub-model \(stub\)')" || fail "the menu did not close"

# The turn waits for neither call.
submit "$session" "Render both"
left="$(wait_settled 20 "$session" -F "Answer 2")" || fail "the turn never went on"
dump "the calls, left to the background" "$left"
expect_has "$left" -F "Running in the background (↓ to manage)" "the calls do not say where they went"
expect_has "$left" -E "^$SUMMARY_RE.* · 2 MCP tasks still running$" "the receipt does not count what still runs"
expect_has "$left" -E " for [0-9]s · " "the turn was held up by its calls"
expect_has "$left" -E "$(footer_model_re 'stub-model \(stub\) · 2 MCP tasks')" "the footer does not count the tasks"
expect_file_has "$SMOKE_TMP/request-2" -F "Queued" "the model was not told what the server says"

# The list behind ↓ has both, told apart by what they were given, and stops one.
keys "$session" Down
keys "$session" Enter
list="$(wait_pane 5 "$session" -F "Enter to view · x to stop · Esc to close")" || fail "↓ does not open the list"
dump "the list" "$list"
expect_has "$list" -F "2 running" "the list miscounts what runs"
expect_has "$list" -E '^ *❯ studio - render +[0-9]+s$' "the older call is not the highlighted row"
expect_has "$list" -F 'MCP task · scene: "intro" · started by the main agent' "nothing tells the call from the other one"
keys "$session" Enter
page="$(wait_pane 5 "$session" -F "MCP task details")" || fail "a task has no page"
dump "a task's page" "$page"
expect_has "$page" -F "Pass 1 of 2" "the page does not show what the server is doing"
keys "$session" x
wait_file 5 "$SMOKE_TMP/stopped" -Fx job-intro || fail "the server was not told to stop the task"
keys "$session" Escape
after="$(wait_settled 10 "$session" -F 'MCP task "studio - render" was stopped')" || fail "nothing says that the task was stopped"
dump "one of them stopped" "$after"
expect_has "$after" -E "$(footer_model_re 'stub-model \(stub\) · 1 MCP task')" "the stopped task still counts"

# The other is the server's own business: quitting leaves it alone, and the
# conversation finds it again.
submit "$session" /quit
wait_gone 10 "$session" || fail "the app did not quit"
expect_eq "$(wc -l <"$SMOKE_TMP/stopped" | tr -d ' ')" 1 "quitting stopped the other task"
resumed="${S}_resumed"
launch -c "$work" "$resumed" 90 34 "$app --continue"
back="$(wait_pane 15 "$resumed" -E "$(footer_model_re 'stub-model \(stub\) · 1 MCP task')")" || fail "the resumed conversation lost its task"
dump "resumed" "$back"
touch "$gate"
asked="$(wait_pane 10 "$resumed" -F "Keep the render?")" || fail "the task's question was not put"
dump "the task asks" "$asked"
expect_has "$asked" -F 'MCP server "studio" asks for your approval · render' "the question does not say whose it is"
keys "$resumed" Enter
done="$(wait_settled 20 "$resumed" -F 'MCP task "studio - render" completed')" || fail "the task's end went unsaid"
dump "the task's result" "$done"
expect_has "$done" -F "  ⎿  User accepted “Keep the render?”" "nothing says what the user answered"
expect_lacks "$done" -F "· 1 MCP task" "the finished task still counts"
# The first two requests are the turn that made the calls, the third reports
# the stopped one, and the fourth the result.
wait_for 10 "$resumed" -F "● Answer 4" || fail "the result started no turn"
python3 - "$SMOKE_TMP" <<'PY' || fail "the model did not read the result, or not whose it is"
import json, pathlib, re, sys

asked = json.loads(pathlib.Path(sys.argv[1], "request-4").read_text())["messages"]
told = [m["content"] for m in asked if m["role"] == "tool"]
ids = [re.search(r"in the background: (\w+)\.", text)[1] for text in told]
note = asked[-1]["content"]
assert f'MCP task "studio - render" completed (task {ids[1]}).\nRendered job-outro.mp4' in note, note
PY
tmux kill-session -t "$resumed"
