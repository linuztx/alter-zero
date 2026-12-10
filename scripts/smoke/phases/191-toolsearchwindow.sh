#!/usr/bin/env bash
# Phase 191 — a window the probe learns after the MCP servers connect re-splits their tools

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Tool search's `auto` split against a window learned late
# (docs/tools/tool-search.md *When tools defer*), through the REAL backend
# against a stub provider that holds its model list back until this phase
# releases it, and a stdio MCP server whose ten tools carry about 7,500
# tokens of schema: under the 10,000-token cap an unknown window defers at,
# over 5% of the 100,000-token window the list names.
#   1. the server connects and the first message goes out before the window
#      is known, so the request offers its tools themselves;
#   2. the list is released: the footer's gauge learns the 100k window;
#   3. Ctrl+D lists the tools by name at once, before another message;
#   4. the next request offers `toolsearch` in their place, its reminder
#      listing them by name.
S191="${S}_toolsearchwindow"
WORK="$(work_dir toolsearchwindow)"
MCP_DIR="$SMOKE_TMP/mcp191"
mkdir -p "$MCP_DIR"
# Ten tools of 150 short sentences each, about 750 tokens apiece: a
# description is cut at 4,096 characters (`MAX_TOOL_DESCRIPTION_CHARS`).
python3 - "$MCP_DIR/listed.json" <<'PY'
import json, sys
description = ("Echo the text back. " * 150).strip()
schema = {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}
names = ["echo_text"] + ["echo_text_%d" % n for n in range(2, 11)]
listed = {"jsonrpc": "2.0", "id": 2, "result": {"resultType": "complete", "tools": [
    {"name": name, "description": description, "inputSchema": schema} for name in names]}}
with open(sys.argv[1], "w") as f:
    f.write(json.dumps(listed) + "\n")
PY
cat >"$MCP_DIR/server.sh" <<MCPSRV
#!/bin/sh
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"_meta":{"io.modelcontextprotocol/serverInfo":{"name":"fixture","version":"1.0"}}}}'
cat "$MCP_DIR/listed.json"
while IFS= read -r line; do :; done
MCPSRV
cat >"$SMOKE_CFG/mcp.json" <<MCPJSON
{"mcpServers": {"fixture": {"type": "stdio", "command": "sh", "args": ["$MCP_DIR/server.sh"]}}}
MCPJSON

# The provider: its model list waits for the release file, and every chat
# request is logged on one line and answered with a short reply. Threaded,
# so the held list doesn't hold the chat.
STUB_LOG="$SMOKE_TMP/stub191.log"
RELEASE="$SMOKE_TMP/release191"
: >"$STUB_LOG"
STUB_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
python3 - "$STUB_PORT" "$STUB_LOG" "$RELEASE" <<'PY' &
import json, os, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

port, log, release = int(sys.argv[1]), sys.argv[2], sys.argv[3]
lock = threading.Lock()

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        for _ in range(600):
            if os.path.exists(release):
                break
            time.sleep(0.1)
        listed = {"object": "list", "data": [{"id": "stub-model", "context_length": 100000}]}
        self.send(json.dumps(listed).encode(), "application/json")

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length") or 0)).decode()
        with lock:
            with open(log, "a") as f:
                f.write(body.replace("\n", " ") + "\n")
        frames = [{"choices": [{"delta": {"content": "Noted."}}]},
                  {"choices": [{"delta": {}, "finish_reason": "stop"}]}]
        data = "".join("data: %s\n\n" % json.dumps(f) for f in frames) + "data: [DONE]\n\n"
        self.send(data.encode(), "text/event-stream")

    def send(self, data, kind):
        self.send_response(200)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_args):
        pass

ThreadingHTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
STUB_PID=$!
smoke_on_exit kill "$STUB_PID"
# The probe asks once, at startup: a stub not yet listening would fail it.
for _ in $(seq 1 30); do
	if python3 -c "import socket, sys; s = socket.socket(); s.settimeout(0.2); sys.exit(0 if s.connect_ex(('127.0.0.1', $STUB_PORT)) == 0 else 1)" 2>/dev/null; then
		break
	fi
	sleep 0.1
done
PROVIDERS="$SMOKE_TMP/providers191.toml"
cat >"$PROVIDERS" <<EOF
[providers.stub]
name = "Stub"

[providers.stub.kwargs]
api_base = "http://127.0.0.1:$STUB_PORT/v1"
EOF
# No permission gate, and NO_PROXY keeps a developer's proxy off the loopback.
ENV191="NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PERMISSIONS=0 ALTER_ZERO_PROVIDERS_FILE=$PROVIDERS ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in"

# requests — how many requests the stub has logged.
requests() { wc -l <"$STUB_LOG" | tr -d ' '; }
# requests_past N — whether the stub has logged more than N requests.
requests_past() { [ "$(requests)" -gt "$1" ]; }
# ask SESSION TEXT — send a message and wait for its request and reply.
ask() {
	local before
	before="$(requests)"
	submit "$1" "$2"
	poll 15 requests_past "$before" || fail "the message '$2' sent no request"
	wait_for 15 "$1" -F "Noted." || fail "the stub's reply to '$2' never showed"
}

# 1. The server connects while the window is unknown: its tools ride the
#    request, under the 10,000-token cap.
launch -c "$WORK" "$S191" 100 36 "env $ENV191 $BIN_ABS"
submit "$S191" "/mcp"
wait_for 15 "$S191" -F "fixture · ✔ connected · 10 tools" || fail "the MCP server never connected"
keys "$S191" Escape
wait_for 5 "$S191" -E '^❯' || fail "/mcp did not close"
ask "$S191" "first message"
first="$(tail -n 1 "$STUB_LOG")"
expect_has "$first" -F '"mcp__fixture__echo_text"' "an unknown window did not offer the server's tools"
expect_lacks "$first" -F '"toolsearch"' "an unknown window offered toolsearch for tools under the cap"

# 2. The model list answers: the footer's gauge reads the 100k window.
touch "$RELEASE"
footer="$(wait_pane 15 "$S191" -F "/100k")" || fail "the footer never learned the 100k window"
dump "the footer once the window is known" "$footer"

# 3. The context the next request derives lists them already.
keys "$S191" C-d
listing="$(wait_pane 5 "$S191" -F "fixture: echo_text")" || fail "Ctrl+D does not list the tools the learned window deferred"
dump "Ctrl+D once the window is known" "$listing"
keys "$S191" q
wait_for 5 "$S191" -E '^❯' || fail "q did not close Ctrl+D"

# 4. 5% of 100k is less than the tools' schemas: they now wait for a search.
ask "$S191" "second message"
last="$(tail -n 1 "$STUB_LOG")"
expect_has "$last" -F '"toolsearch"' "the window learned late did not defer the server's tools"
expect_lacks "$last" -F '"mcp__fixture__echo_text"' "the request after the window was learned still offers the tools"
expect_has "$last" -F 'fixture: echo_text, echo_text_10' "the request's reminder does not list the deferred tools"
tmux kill-session -t "$S191" 2>/dev/null || true
