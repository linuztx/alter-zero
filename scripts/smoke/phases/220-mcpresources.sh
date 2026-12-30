#!/usr/bin/env bash
# Phase 220 — /mcp counts all a server offers, and its resources are read
#
# A stdio server has one of everything: tools, resources, prompts and skills.
# Its page counts them on one row and lists each kind. `@` names a resource in
# a message, and the stub provider's model reads it, unasked in manual mode. An
# address the server never listed is asked about, until the user says not to.
# See docs/extensions/mcp-resources.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

session="${S}_resources"
work="$(work_dir)"
printf '# Ports\n' >"$work/README.md"
cat >"$SMOKE_TMP/server.py" <<'PY'
import json, sys

TEXT = {"lib://readme": "The app listens on port 8080.", "lib://ports": "8080 app, 9090 metrics",
        "lib://logs/monday": "All quiet.", "lib://logs/tuesday": "Rain."}
SKILL = "skill://release-notes/SKILL.md"
ANSWERS = {
    "server/discover": {
        "supportedVersions": ["2026-07-28"],
        "capabilities": {"tools": {}, "resources": {}, "prompts": {},
                         "extensions": {"io.modelcontextprotocol/skills": {}}},
        "_meta": {"io.modelcontextprotocol/serverInfo": {"name": "docs", "version": "1"}}},
    "tools/list": {"tools": [{"name": "search", "inputSchema": {"type": "object"}}]},
    "resources/list": {"resources": [
        {"uri": "lib://readme", "name": "readme", "title": "Read me",
         "description": "What the app is and how it starts", "mimeType": "text/markdown"},
        {"uri": "lib://ports", "name": "ports"}]},
    "resources/templates/list": {"resourceTemplates": [
        {"uriTemplate": "lib://logs/{day}", "name": "logs", "description": "One day's log"}]},
    "prompts/list": {"prompts": [{"name": "brief"}]},
    "skills/list": {"skills": [{
        "uri": SKILL, "frontmatter": {"name": "release-notes", "description": "Write release notes"},
        "resources": [{"uri": SKILL, "digest": "sha256:" + 64 * "0", "size": 1}]}]},
}

for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    method, uri = message["method"], (message.get("params") or {}).get("uri")
    answer = {"jsonrpc": "2.0", "id": message["id"]}
    if method == "resources/read" and uri in TEXT:
        contents = [{"uri": uri, "mimeType": "text/markdown", "text": TEXT[uri]}]
        answer["result"] = {"resultType": "complete", "contents": contents}
    elif method in ANSWERS:
        answer["result"] = {"resultType": "complete", "ttlMs": 60000, "cacheScope": "public",
                            **ANSWERS[method]}
    else:
        answer["error"] = {"code": -32601, "message": "Method not found"}
    print(json.dumps(answer), flush=True)
PY
cat >"$SMOKE_CFG/mcp.json" <<EOF
{"mcpServers": {"docs": {"command": "python3", "args": ["$SMOKE_TMP/server.py"]}}}
EOF
# The model reads the page it is asked about, then answers. Each request lands
# in a file of its own.
python3 - "$SMOKE_TMP" <<'PY' &
import json, pathlib, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

root = pathlib.Path(sys.argv[1])
CALLS = {"Is @docs:lib://readme still right?": [
    ("readmcpresource", {"server": "docs", "uri": "lib://readme"})],
    "What happened on monday?": [
        ("readmcpresource", {"server": "docs", "uri": "lib://logs/monday"})],
    "And on tuesday?": [
        ("readmcpresource", {"server": "docs", "uri": "lib://logs/tuesday"})]}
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
app="env $CFG_ENV_NOHIST NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in $BIN_ABS"
launch -c "$work" "$session" 90 34 "$app"

# The lists come in after the connect, each on its own, so the row fills up on
# an open page.
submit "$session" /mcp
wait_for 15 "$session" -F "docs · ✔ connected · 1 tool" || fail "the server never connected"
keys "$session" Enter
page="$(wait_pane 10 "$session" -E '^  Capabilities: +1 tool · 2 resources · 1 prompt · 1 skill$')" || fail "one row does not count all that the server offers"
dump "the server's page" "$page"
expect_lacks "$page" -E '^  (Tools|Resources|Prompts|Skills):' "a kind is counted on a row of its own"
for action in "1. View tools" "2. View resources" "3. View prompts" "4. View skills"; do
	expect_has "$page" -F "$action" "the page has no '$action'"
done
keys "$session" Down
wait_for 5 "$session" -E '^ *❯ 2\. View resources' || fail "↓ does not reach the resources"
keys "$session" Enter
list="$(wait_pane 5 "$session" -F "Resources for docs")" || fail "the resources did not open"
dump "the resources" "$list"
expect_has "$list" -F "2 resources · 1 template" "the list miscounts what there is to read"
expect_has "$list" -E '^ *❯ 1\. Read me +lib://readme$' "a resource is not listed by its title and URI"
expect_has "$list" -F "lib://logs/{day}" "the template is not listed"
keys "$session" Enter
wait_for 5 "$session" -F "What the app is and how it starts" || fail "a resource's page does not describe it"
keys "$session" C-c
wait_for 5 "$session" -E "$(footer_model_re 'stub-model \(stub\)')" || fail "the menu did not close"

# A resource is named in a message like a file, under the files.
type_text "$session" "Is @read"
band="$(wait_pane 5 "$session" -E '^  Read me +docs:lib://readme +MCP$')" || fail "@ does not offer the resource"
dump "@ in a message" "$band"
expect_has "$band" -E '^→ README\.md .* File$' "the resources come before the files"
keys "$session" Down
wait_for 5 "$session" -E '^→ Read me +docs:lib://readme +MCP$' || fail "↓ does not reach the resource"
keys "$session" Enter
wait_for 5 "$session" -E '^❯ Is @docs:lib://readme *$' || fail "the resource is not named in the box"
submit "$session" "still right?"
answered="$(wait_settled 10 "$session" -F "Answer 2")" || fail "the turn never ended"
dump "the turn that read it" "$answered"
expect_has "$answered" -F "● ReadMcpResource(docs: lib://readme)" "the read has no cell"
expect_lacks "$answered" -F "Do you want to" "reading a resource asked for approval"
python3 - "$SMOKE_TMP" <<'PY' || fail "the model was not offered the resource tools, or did not read the page"
import json, pathlib, sys

first, second = (json.loads(pathlib.Path(sys.argv[1], f"request-{n}").read_text()) for n in (1, 2))
tools = {tool["function"]["name"] for tool in first["tools"]}
assert {"listmcpresources", "readmcpresource"} <= tools, tools
assert "The app listens on port 8080." in second["messages"][-1]["content"], second["messages"][-1]
PY

# A template filled in is the model's own address, and goes to the server only
# with the user's yes.
submit "$session" "What happened on monday?"
prompt="$(wait_pane 10 "$session" -F "Do you want to proceed?")" || fail "an unlisted address was read unasked"
dump "the question about an unlisted address" "$prompt"
expect_has "$prompt" -F 'Docs - resources/read(uri: "lib://logs/monday") (MCP)' "the question does not show the address"
expect_has "$prompt" -F "The server hasn't listed this resource." "the question does not say why it is asked"
keys "$session" 2
wait_settled 10 "$session" -F "Answer 4" >/dev/null || fail "the approved read did not end the turn"
grep -qF "All quiet." "$SMOKE_TMP/request-4" || fail "the approved read brought nothing"
submit "$session" "And on tuesday?"
answered="$(wait_settled 10 "$session" -F "Answer 6")" || fail "a read of a server the user trusts was asked about again"
grep -qF "Rain." "$SMOKE_TMP/request-6" || fail "the trusted read brought nothing"
grep -qF "mcp__docs__resources/read" "$SMOKE_CFG/permissions.json" || fail "the rule was not kept"
tmux kill-session -t "$session"
