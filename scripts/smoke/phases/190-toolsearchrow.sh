#!/usr/bin/env bash
# Phase 190 — /settings changes Tool search, Web search and Web fetch on the next request

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The /settings **Tool search** row (docs/tools/tool-search.md *When tools
# defer*, docs/config/settings.md), driven through the REAL backend against a
# stub provider that logs every request, and a one-tool stdio MCP server whose
# schema fits any budget, so `auto` keeps it loaded:
#   1. the row reads `auto`, and the first request offers the tool itself;
#   2. cycled to `on` — a `Tool search: on` toast, Ctrl+D listing the tool by
#      name in the reminder, the next request offering `toolsearch` in its
#      place, and `"tool_search": "on"` in this directory's settings.json;
#   3. cycled to `off` — the listing gone from Ctrl+D again.
#   4. The two native web rows (docs/tools/web.md) change the request
#      independently. Only a cycled row persists. No web tool is called.
#   5. A bad user file withdraws both rows and says how to restore them.
S190="${S}_toolsearchrow"
WORK="$(work_dir toolsearchrow)"
MCP_DIR="$SMOKE_TMP/mcp190"
mkdir -p "$MCP_DIR"
cat >"$MCP_DIR/server.sh" <<'MCPSRV'
#!/bin/sh
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"_meta":{"io.modelcontextprotocol/serverInfo":{"name":"fixture","version":"1.0"}}}}'
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"resultType":"complete","tools":[{"name":"echo_text","description":"Echo the text back.","inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}}]}}'
while IFS= read -r line; do :; done
MCPSRV
cat >"$SMOKE_CFG/mcp.json" <<MCPJSON
{"mcpServers": {"fixture": {"type": "stdio", "command": "sh", "args": ["$MCP_DIR/server.sh"]}}}
MCPJSON

# The provider: every request is logged on one line and answered with a
# short reply.
STUB_LOG="$SMOKE_TMP/stub190.log"
: >"$STUB_LOG"
STUB_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
python3 - "$STUB_PORT" "$STUB_LOG" <<'PY' &
import json, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

port, log = int(sys.argv[1]), sys.argv[2]

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send(b'{"object":"list","data":[{"id":"stub-model"}]}', "application/json")

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length") or 0)).decode()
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

HTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
STUB_PID=$!
smoke_on_exit kill "$STUB_PID"
PROVIDERS="$SMOKE_TMP/providers190.toml"
cat >"$PROVIDERS" <<EOF
[providers.stub]
name = "Stub"

[providers.stub.kwargs]
api_base = "http://127.0.0.1:$STUB_PORT/v1"
EOF
# No permission gate, and NO_PROXY keeps a developer's proxy off the loopback.
ENV190="NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PERMISSIONS=0 ALTER_ZERO_PROVIDERS_FILE=$PROVIDERS ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in"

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
# cycle_row SESSION QUERY LABEL WANT — narrow /settings, cycle the row with
# Space, read the toast, and close the menu. The query is one word of its
# description: a space would cycle the highlighted row instead.
cycle_row() {
	local sess="$1" query="$2" label="$3" want="$4"
	submit "$sess" "/settings"
	wait_for 5 "$sess" -F "Type to search" || fail "/settings did not open"
	type_text "$sess" "$query"
	wait_for 5 "$sess" -F "(1/1)" || fail "typing '$query' did not narrow /settings to its row"
	keys "$sess" Space
	wait_for 5 "$sess" -F "$label: $want" || fail "no '$label: $want' toast after Space"
	keys "$sess" Escape
	wait_for 5 "$sess" -F "Hide thinking" || fail "Esc did not clear the search"
	keys "$sess" Escape
	wait_for 5 "$sess" -E '^❯' || fail "Esc did not close /settings"
}

# 1. auto: a one-tool server fits the budget, so its tool rides the request.
launch -c "$WORK" "$S190" 100 36 "env $ENV190 $BIN_ABS"
submit "$S190" "/mcp"
wait_for 15 "$S190" -F "fixture · ✔ connected · 1 tool" || fail "the MCP server never connected"
keys "$S190" Escape
wait_for 5 "$S190" -E '^❯' || fail "/mcp did not close"
submit "$S190" "/settings"
wait_for 5 "$S190" -F "Type to search" || fail "/settings did not open"
type_text "$S190" "schemas"
row="$(wait_pane 5 "$S190" -F "(1/1)")" || fail "typing 'schemas' did not narrow /settings to its row"
dump "the Tool search row" "$row"
expect_has "$row" -E "Tool search +auto" "the Tool search row does not read auto by default"
keys "$S190" Escape
wait_for 5 "$S190" -F "Hide thinking" || fail "Esc did not clear the search"
keys "$S190" Escape
wait_for 5 "$S190" -E '^❯' || fail "Esc did not close /settings"
ask "$S190" "first message"
expect_file_has "$STUB_LOG" -F '"mcp__fixture__echo_text"' "auto did not offer the server's tool"

# 2. on: the tool waits for a search, at once.
cycle_row "$S190" schemas "Tool search" on
keys "$S190" C-d
listing="$(wait_pane 5 "$S190" -F "fixture: echo_text")" || fail "Ctrl+D does not list the deferred tool"
dump "Ctrl+D with Tool search on" "$listing"
expect_has "$listing" -F "The following tools are deferred" "Ctrl+D lacks the listing's header"
keys "$S190" q
wait_for 5 "$S190" -E '^❯' || fail "q did not close Ctrl+D"
ask "$S190" "second message"
last="$(tail -n 1 "$STUB_LOG")"
expect_has "$last" -F '"toolsearch"' "the request after 'on' does not offer toolsearch"
expect_lacks "$last" -F '"mcp__fixture__echo_text"' "the request after 'on' still offers the deferred tool"
wait_file 5 "$SMOKE_CFG/settings.json" -E '"tool_search": *"on"' ||
	fail "settings.json does not record Tool search on: $(cat "$SMOKE_CFG/settings.json" 2>/dev/null)"

# 3. off: the listing goes with the deferral.
cycle_row "$S190" schemas "Tool search" off
keys "$S190" C-d
wait_for 5 "$S190" -F "C O N T E X T" || fail "Ctrl+D never opened"
off_context="$(pane "$S190")"
dump "Ctrl+D with Tool search off" "$off_context"
expect_lacks "$off_context" -F "The following tools are deferred" "the listing outlived Tool search off"
keys "$S190" q
wait_for 5 "$S190" -E '^❯' || fail "q did not close Ctrl+D"

# 4. The web tools start on and stay available without MCP. The one-run
#    override must stay out of the file when the other row changes.
expect_has "$last" -F '"websearch"' "Tool search on deferred websearch"
expect_has "$last" -F '"webfetch"' "Tool search on deferred webfetch"
WEB="${S}_webrows"
launch -c "$WORK" "$WEB" 100 36 "env $ENV190 ALTER_ZERO_MCP=0 ALTER_ZERO_WEBFETCH=0 $BIN_ABS"
ask "$WEB" "one-run override"
last="$(tail -n 1 "$STUB_LOG")"
expect_has "$last" -F '"websearch"' "MCP off withdrew websearch"
expect_lacks "$last" -F '"webfetch"' "the run ignored ALTER_ZERO_WEBFETCH=0"
cycle_row "$WEB" websearch "Web search" false
wait_file 5 "$SMOKE_CFG/settings.json" -E '"websearch": *false' || fail "Web search off was not saved"
expect_lacks "$(cat "$SMOKE_CFG/settings.json")" -F '"webfetch"' "a one-run Web fetch override stuck"
cycle_row "$WEB" webfetch "Web fetch" true
ask "$WEB" "after changing the web rows"
last="$(tail -n 1 "$STUB_LOG")"
expect_lacks "$last" -F '"websearch"' "the new request still offered websearch"
expect_has "$last" -F '"webfetch"' "the new request did not offer webfetch"

# 5. The saved preferences survive an unusable configuration.
before="$(cat "$SMOKE_CFG/settings.json")"
printf '%s\n' '[websearch]' 'providers = ["typo"]' >"$SMOKE_CFG/tools.toml"
BROKEN="${S}_badweb"
launch -c "$WORK" "$BROKEN" 100 36 "env $ENV190 ALTER_ZERO_MCP=0 $BIN_ABS"
submit "$BROKEN" "/settings"
wait_for 5 "$BROKEN" -F "Type to search" || fail "/settings did not open"
type_text "$BROKEN" web
for label in "Web search" "Web fetch"; do
	wait_for 5 "$BROKEN" -E "$label +false \(unavailable\)" || fail "a bad tools.toml left $label available"
done
keys "$BROKEN" Enter
wait_for 5 "$BROKEN" -F "fix tools.toml and restart" || fail "the unavailable row did not explain the fix"
[ "$before" = "$(cat "$SMOKE_CFG/settings.json")" ] || fail "an unavailable row saved a change"
