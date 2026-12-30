#!/usr/bin/env bash
# Phase 218 — an MCP server asks the user, and the answer goes to it alone
#
# Two stdio servers ask in the middle of a call. The newer one answers the
# call with a form and is asked again with what the user filled in, which the
# model never reads. The older one sends a request of its own and takes it
# back, so its question leaves the screen by itself. See
# docs/extensions/mcp-elicitation.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

session="${S}_elicit"
work="$(work_dir)"
gate="$SMOKE_TMP/gate"
# What the user answered lands in a file, a line for each time the call was
# made again.
cat >"$SMOKE_TMP/newer.py" <<'PY'
import json, sys

FORM = {"type": "object", "required": ["environment"], "properties": {
    "environment": {"type": "string", "title": "Environment", "enum": ["staging", "production"]},
    "note": {"type": "string", "title": "Note", "description": "What to say in the channel"}}}
ASKS = {"resultType": "input_required", "requestState": "round-1", "inputRequests": {
    "deploy": {"method": "elicitation/create", "params": {
        "mode": "form", "message": "Where should 2.4.1 go?", "requestedSchema": FORM}}}}
ANSWERS = {
    "server/discover": {"supportedVersions": ["2026-07-28"], "capabilities": {"tools": {}},
                        "_meta": {"io.modelcontextprotocol/serverInfo": {"name": "ops", "version": "1"}}},
    "tools/list": {"tools": [{"name": "deploy", "inputSchema": {"type": "object"}}]},
}

for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    method, params = message["method"], message.get("params") or {}
    answer = {"jsonrpc": "2.0", "id": message["id"]}
    if method == "tools/call" and "inputResponses" not in params:
        answer["result"] = ASKS
    elif method == "tools/call":
        with open(sys.argv[1], "a") as log:
            log.write(json.dumps([params["requestState"], params["inputResponses"]]) + "\n")
        text = {"accept": "Deployed.", "cancel": "Nothing was deployed."}
        said = params["inputResponses"]["deploy"]["action"]
        answer["result"] = {"resultType": "complete", "content": [{"type": "text", "text": text[said]}]}
    elif method in ANSWERS:
        answer["result"] = {"resultType": "complete", "ttlMs": 60000, "cacheScope": "public",
                            **ANSWERS[method]}
    else:
        answer["error"] = {"code": -32601, "message": "Method not found"}
    print(json.dumps(answer), flush=True)
PY
cat >"$SMOKE_TMP/older.py" <<'PY'
import json, os, sys, time

def send(message):
    print(json.dumps({"jsonrpc": "2.0", **message}), flush=True)

for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    if "id" not in message or method is None:
        continue
    if method == "initialize":
        result = {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}},
                  "serverInfo": {"name": "bank", "version": "1"}}
    elif method == "tools/list":
        result = {"tools": [{"name": "pay", "inputSchema": {"type": "object"}}]}
    elif method == "tools/call":
        send({"id": "ask-1", "method": "elicitation/create", "params": {
            "mode": "url", "elicitationId": "e1", "message": "Confirm the payment",
            "url": "https://bank.example/confirm?id=1"}})
        while not os.path.exists(sys.argv[1]):
            time.sleep(0.02)
        send({"method": "notifications/cancelled", "params": {"requestId": "ask-1"}})
        result = {"content": [{"type": "text", "text": "Nobody confirmed."}]}
    else:
        send({"id": message["id"], "error": {"code": -32601, "message": "Method not found"}})
        continue
    send({"id": message["id"], "result": result})
PY
cat >"$SMOKE_CFG/mcp.json" <<EOF
{"mcpServers": {"ops": {"command": "python3", "args": ["$SMOKE_TMP/newer.py", "$SMOKE_TMP/answers"]},
                "bank": {"command": "python3", "args": ["$SMOKE_TMP/older.py", "$gate"]}}}
EOF
# The model makes the call it is asked for, then answers. Each request lands in a
# file of its own.
python3 - "$SMOKE_TMP" <<'PY' &
import json, pathlib, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

root = pathlib.Path(sys.argv[1])
CALLS = {"Deploy it": [("mcp__ops__deploy", {})], "Pay for it": [("mcp__bank__pay", {})]}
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
wait_for 15 "$session" -F "ops · ✔ connected" && wait_for 15 "$session" -F "bank · ✔ connected" || fail "the servers never connected"
keys "$session" Escape
wait_for 5 "$session" -E "$(footer_model_re 'stub-model \(stub\)')" || fail "the menu did not close"

# The question takes the composer's place and says who asks. The answer is the
# server's: the model only learns that there was one.
submit "$session" "Deploy it"
form="$(wait_pane 10 "$session" -F 'MCP server "ops" asks for input · deploy')" || fail "the server's question is not on screen"
dump "the form" "$form"
for expect in "Where should 2.4.1 go?" "Environment" "❯ 1. staging" "2. production"; do
	expect_has "$form" -F "$expect" "the form is missing '$expect'"
done
keys "$session" 2
wait_for 5 "$session" -F "What to say in the channel" || fail "a choice does not go on to the next field"
submit "$session" "after lunch"
review="$(wait_pane 5 "$session" -F "Review your answers")" || fail "the answers are not shown before they are sent"
dump "before it is sent" "$review"
expect_has "$review" -F "→ after lunch" "an answer is missing from the review"
keys "$session" Enter
sent="$(wait_settled 10 "$session" -F "Answer 2")" || fail "the turn never ended"
dump "the answered call" "$sent"
expect_has "$sent" -F '⎿  User accepted “Where should 2.4.1 go?”' "the cell does not say how the question went"
expect_eq "$(cat "$SMOKE_TMP/answers")" '["round-1", {"deploy": {"action": "accept", "content": {"environment": "production", "note": "after lunch"}}}]' "the server was told something else"
expect_file_has "$SMOKE_TMP/request-2" -F "Deployed." "the model did not read the result"
expect_file_lacks "$SMOKE_TMP/request-2" -F "after lunch" "the model read what the user answered"

# Esc is no answer. The server is told, and the turn goes on.
submit "$session" "Deploy it"
wait_for 10 "$session" -F "Where should 2.4.1 go?" || fail "the question did not come again"
wait_for 5 "$session" -F 'asks for input · deploy' || fail "the second question is not on screen"
keys "$session" Escape
dismissed="$(wait_settled 10 "$session" -F "Answer 4")" || fail "Esc stopped the turn"
dump "a question put away" "$dismissed"
expect_has "$dismissed" -F '⎿  User dismissed “Where should 2.4.1 go?”' "the cell does not say that it was put away"
expect_eq "$(tail -n 1 "$SMOKE_TMP/answers")" '["round-1", {"deploy": {"action": "cancel"}}]' "the server was not told that nobody answered"

# An older server asks over the connection. Its page is shown with where it
# leads, and goes when the server no longer waits.
submit "$session" "Pay for it"
visit="$(wait_pane 10 "$session" -F 'MCP server "bank" asks you to open a page')" || fail "the older server's question is not on screen"
dump "a page to visit" "$visit"
expect_has "$visit" -F "https://bank.example/confirm?id=1" "the page's address is not shown"
touch "$gate"
gone="$(wait_settled 10 "$session" -F "Answer 6")" || fail "the call never ended"
dump "a question taken back" "$gone"
expect_has "$gone" -F "bank no longer needs an answer to “Confirm the payment”" "nothing says why the question is gone"
expect_lacks "$gone" -F "asks you to open a page" "the question stayed on screen"
tmux kill-session -t "$session"
