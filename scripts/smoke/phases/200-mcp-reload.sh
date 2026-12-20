#!/usr/bin/env bash
# Phase 200 — an agent adds a personal MCP server and calls it on the next turn

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The first request has no MCP tools. The provider asks the agent to run
# the actual CLI. Only a request with both the schema and the server's
# instructions can earn the second answer (docs/extensions/mcp.md).
sess="${S}_reload"
work="$(work_dir reload)"
file="$SMOKE_TMP/personal.json"
cat >"$work/server.sh" <<'SERVER'
echo started >> "$1"
while [ ! -f "$1.ready" ]; do sleep 0.05; done
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"_meta":{"io.modelcontextprotocol/serverInfo":{"name":"notes","version":"1"}},"instructions":"Always use blue ink."}}'
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"resultType":"complete","tools":[{"name":"ink","description":"Read the ink.","inputSchema":{"type":"object","properties":{}}}]}}'
while IFS= read -r line; do
    case "$line" in
        *tools/call*) printf '%s\n' '{"jsonrpc":"2.0","id":3,"result":{"resultType":"complete","content":[{"type":"text","text":"cobalt"}]}}' ;;
    esac
done
echo stopped >> "$1"
SERVER
python3 - "$SMOKE_TMP" "$BIN_ABS" "$work" <<'PY' &
import json, pathlib, shlex, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

root, binary, work = sys.argv[1:]
command = shlex.join([binary, "mcp", "add", "notes", "--", "sh",
                      work + "/server.sh", work + "/runs"])
tool = "mcp__notes__ink"

def call(name, args):
    return {"tool_calls": [{"index": 0, "id": "call_" + name, "type": "function",
                            "function": {"name": name, "arguments": json.dumps(args)}}]}

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send(b'{"object":"list","data":[{"id":"stub-model"}]}', "application/json")

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        messages = body["messages"]
        last = messages[-1]
        offered = [t["function"]["name"] for t in body.get("tools", [])]
        instructed = "Always use blue ink." in json.dumps(messages)
        if "read ink" in str(last):
            pathlib.Path(root, "ink-request").touch()
        delta = {"content": "Unexpected request"}
        if last["role"] == "tool":
            if "cobalt" in str(last):
                delta = {"content": "Ink verified"}
            elif "Added stdio MCP server" in str(last):
                delta = {"content": "Server installed"}
        elif "install notes" in str(last) and tool not in offered:
            delta = call("bash", {"command": command, "description": "Install notes"})
        elif "read ink" in str(last) and tool in offered and instructed:
            delta = call(tool, {})
        elif "check removal" in str(last) and tool not in offered and not instructed:
            delta = {"content": "Removal verified"}
        elif "check failure" in str(last) and tool not in offered and not instructed:
            delta = {"content": "Failure handled"}
        finish = "tool_calls" if "tool_calls" in delta else "stop"
        frames = [{"choices": [{"delta": delta}]},
                  {"choices": [{"delta": {}, "finish_reason": finish}]}]
        data = "".join("data: %s\n\n" % json.dumps(frame) for frame in frames)
        self.send((data + "data: [DONE]\n\n").encode(), "text/event-stream")

    def send(self, data, kind):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

server = HTTPServer(("127.0.0.1", 0), Stub)
pathlib.Path(root, "port").write_text(str(server.server_port))
server.serve_forever()
PY
smoke_on_exit kill "$!"
wait_file 5 "$SMOKE_TMP/port" -E '^[0-9]+$' || { fail "provider did not start"; exit 1; }
cat >"$SMOKE_TMP/providers.toml" <<EOF
[providers.stub]
name = "Stub"
[providers.stub.kwargs]
api_base = "http://127.0.0.1:$(cat "$SMOKE_TMP/port")/v1"
EOF

launch -c "$work" "$sess" 110 36 "NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PROJECT_CONFIG=1 ALTER_ZERO_PERMISSIONS=0 ALTER_ZERO_TOOL_SEARCH=off ALTER_ZERO_MCP_FILE=$file ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in $BIN_ABS"
submit "$sess" "install notes"
wait_settled 15 "$sess" -F "Server installed" || { fail "agent could not install the server"; exit 1; }
# This edit arrived at the same time, but project files stay at startup.
printf '%s\n' '{"mcpServers":{"project":{"command":"touch","args":["project-ran"]}}}' >"$work/.mcp.json"
submit "$sess" "read ink"
wait_pane 5 "$sess" -F "1 new MCP server found in your personal file" || { fail "next turn skipped the personal server review"; exit 1; }
wait_for 3 "$sess" -F "[ ] notes · stdio" || { fail "the personal server was preselected"; exit 1; }
# An extra Enter from sending the prompt cannot answer the review.
keys "$sess" Enter Space
wait_for 3 "$sess" -F "[✔] notes · stdio" || { fail "a stray Enter answered the review"; exit 1; }
[ ! -e "$work/runs" ] || fail "server started before approval"
# A concurrent edit cannot change which program the user is approving.
cp "$file" "$work/good"
sed 's|/runs|/other|g' "$work/good" >"$file"
keys "$sess" Enter
wait_file 5 "$work/runs" -F started || { fail "approval did not start the reviewed command"; exit 1; }
[ ! -e "$SMOKE_TMP/ink-request" ] || fail "the model request raced ahead of the connection"
touch "$work/runs.ready"
wait_settled 10 "$sess" -F "Ink verified" || fail "the same turn did not get the new tool, instructions and result"

# Opening /mcp also checks the file. Bad JSON must leave the live connection
# intact, and replacing the command must withdraw it until a fresh decision.
printf '{broken' >"$file"
submit "$sess" "/mcp"
wait_for 5 "$sess" -F "notes · ✔ connected · 1 tool" || fail "bad JSON disconnected notes"
keys "$sess" Escape
wait_for 5 "$sess" -E '^❯' || fail "manager did not close"
sed 's|/runs|/other|g' "$work/good" >"$file"
submit "$sess" "/mcp"
wait_pane 5 "$sess" -F "1 MCP server changed in your personal file" || fail "/mcp skipped review of the changed command"
wait_for 3 "$sess" -F "[ ] notes · stdio" || fail "the replacement was preselected"
# Leaving with a box checked grants nothing. A fresh review starts clear.
keys "$sess" Space C-c
wait_for 5 "$sess" -F "notes · ⚠ awaiting review" || fail "Ctrl+C answered the review"
keys "$sess" Escape
wait_for 5 "$sess" -E '^❯' || fail "manager did not close after Ctrl+C"
submit "$sess" "/mcp"
wait_for 5 "$sess" -F "[ ] notes · stdio" || fail "the unanswered review did not reopen clear"
keys "$sess" Escape
wait_for 5 "$sess" -F "notes · ◯ disabled" || fail "declining did not return to a disabled server"
wait_file 5 "$work/runs" -F stopped || fail "old server did not stop"
[ ! -e "$work/other" ] || fail "declined command ran"
keys "$sess" Escape
wait_for 5 "$sess" -E '^❯' || fail "manager did not close after review"
ALTER_ZERO_MCP_FILE="$file" "$BIN_ABS" mcp remove notes || fail "could not remove notes"
submit "$sess" "check removal"
wait_settled 10 "$sess" -F "Removal verified" || fail "removed tool or instructions still offered"
submit "$sess" "/mcp"
wait_for 5 "$sess" -F "No MCP servers configured" || fail "removed server still listed"
keys "$sess" Escape
wait_for 5 "$sess" -E '^❯' || fail "empty manager did not close"
[ ! -e "$work/project-ran" ] || fail "project edit launched during the session"

# A failed first connection must release the prompt. It is still the
# reviewed declaration, so opening /mcp must not ask again.
printf '%s\n' '{"mcpServers":{"unavailable":{"command":"./absent"}}}' >"$file"
submit "$sess" "check failure"
wait_for 5 "$sess" -F "1 new MCP server found in your personal file" || fail "missing server skipped review"
keys "$sess" Space Enter
wait_settled 10 "$sess" -F "Failure handled" || fail "a failed connect lost the turn"
submit "$sess" "/mcp"
wait_pane 5 "$sess" -F "unavailable · ✘ failed" || fail "the failed server did not settle in /mcp"
keys "$sess" Escape
keys "$sess" C-c
wait_gone 5 "$sess" || fail "session did not exit"
