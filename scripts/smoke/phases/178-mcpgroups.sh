#!/usr/bin/env bash
# Phase 178 — MCP calls fold into the collapsed group

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# docs/tools/tool-groups.md *MCP calls*, driven through the REAL backend against a
# stub provider and a real stdio MCP server, in the DEFAULT view. Every other
# phase but 146, 147 and 177 runs with ALTER_ZERO_VERBOSE=1 exported, so its
# per-call cells stay; the first launch here drops it:
#   - round 1 is a `read` and a slow DeepWiki question in parallel: the open
#     group's cell is `● Calling Deepwiki, reading 1 file…` over the call
#     itself on its row — `⎿  Deepwiki - ask_question(repoName:
#     "linuztx/flaredantic", question: "What does it do?")` — wearing its
#     clock once it has run two seconds, and no `Calling Deepwiki` cell or
#     `Called Deepwiki` line of its own;
#   - round 2 is two more questions in parallel, round 3 a `bash` command and
#     a question the server refuses; while the stub writes the reply the cell
#     counts all of it — `Running 1 shell command, calling Deepwiki 4 times ·
#     1 errored, reading 1 file…` — and the row says the refused call
#     `(errored)`;
#   - the reply closes the group: ONE bullet-less line above it, `Ran 1 shell
#     command, called Deepwiki 4 times · 1 errored, read 1 file (ctrl+o to
#     expand)`, with no per-call line or cell on the screen;
#   - Ctrl+O expands every call whole, the server's error included;
#   - a resize rebuild paints the same one line;
#   - /settings → Verbose output gives every call its own look back at once,
#     and a session launched with Verbose output on keeps it as the turn runs:
#     round 1's `Called Deepwiki` line, round 2's parallel run as one `Called
#     Deepwiki 2 times` line, `● Bash(pwd)`, and the refused call's red cell.
S178="${S}_mcpgroups"
WORK="$(work_dir mcpgroups)"
printf '# Notes\nflaredantic exposes a local port.\n' >"$WORK/notes.md"
LINE178="Ran 1 shell command, called Deepwiki 4 times · 1 errored, read 1 file (ctrl+o to expand)"
ASKED178='  ⎿  Deepwiki - ask_question(repoName: "linuztx/flaredantic", question: "What does it do?")'

# The MCP server: a stdio server of either era answering by method —
# discovery, two tools, a question it takes three seconds over, and a call
# that fails for a repository it does not know, the way DeepWiki does.
MCP_DIR="$SMOKE_TMP/mcp178"
mkdir -p "$MCP_DIR"
cat >"$MCP_DIR/server.py" <<'MCPSRV'
import json, sys, time

TOOLS = [
    {"name": "ask_question", "description": "Ask a question about a GitHub repository.",
     "inputSchema": {"type": "object",
                     "properties": {"repoName": {"type": "string"}, "question": {"type": "string"}},
                     "required": ["repoName", "question"]}},
    {"name": "read_wiki_structure", "description": "List a repository's documentation topics.",
     "inputSchema": {"type": "object", "properties": {"repoName": {"type": "string"}},
                     "required": ["repoName"]}},
]

def send(message):
    sys.stdout.write(json.dumps(message) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    try:
        message = json.loads(line)
    except ValueError:
        continue
    if "id" not in message:
        continue
    rid, method = message["id"], message.get("method")
    if method == "server/discover":
        result = {"resultType": "complete", "supportedVersions": ["2026-07-28"],
                  "capabilities": {"tools": {}}, "ttlMs": 60000, "cacheScope": "public",
                  "_meta": {"io.modelcontextprotocol/serverInfo": {"name": "fixture", "version": "1.0"}}}
    elif method == "initialize":
        result = {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}},
                  "serverInfo": {"name": "fixture", "version": "1.0"}}
    elif method == "tools/list":
        result = {"resultType": "complete", "tools": TOOLS, "ttlMs": 60000, "cacheScope": "public"}
    elif method == "tools/call":
        params = message.get("params") or {}
        args = params.get("arguments") or {}
        if args.get("repoName") == "nope/nope":
            result = {"resultType": "complete", "isError": True,
                      "content": [{"type": "text", "text": "Repository not found: nope/nope"}]}
        else:
            if args.get("question") == "What does it do?":
                time.sleep(3)
            result = {"resultType": "complete",
                      "content": [{"type": "text", "text": "%s: flaredantic tunnels a local port."
                                   % params.get("name")}]}
    else:
        send({"jsonrpc": "2.0", "id": rid, "error": {"code": -32601, "message": "unknown method"}})
        continue
    send({"jsonrpc": "2.0", "id": rid, "result": result})
MCPSRV
cat >"$SMOKE_CFG/mcp.json" <<MCPJSON
{"mcpServers": {"deepwiki": {"type": "stdio", "command": "python3", "args": ["$MCP_DIR/server.py"]}}}
MCPJSON

# The provider: round 1 reads the notes and asks DeepWiki, round 2 asks it two
# more things in parallel, round 3 runs `pwd` and asks about a repository
# that does not exist, then the reply — written slowly, so the open group
# holds still long enough to read.
STUB_LOG="$SMOKE_TMP/stub178.log"
STUB_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
python3 - "$STUB_PORT" "$STUB_LOG" "$WORK/notes.md" <<'PY' &
import json, sys, time
from http.server import BaseHTTPRequestHandler, HTTPServer

port, log, notes = int(sys.argv[1]), sys.argv[2], sys.argv[3]
PROMPT = "smoke178 look"
REPO = "linuztx/flaredantic"

def sse(frames):
    body = "".join("data: %s\n\n" % json.dumps(f) for f in frames) + "data: [DONE]\n\n"
    return body.encode()

def text(message):
    content = message.get("content")
    if isinstance(content, list):
        return " ".join(part.get("text", "") for part in content if isinstance(part, dict))
    return content or ""

def answer(words):
    return [{"choices": [{"delta": {"content": words}}]},
            {"choices": [{"delta": {}, "finish_reason": "stop"}]}]

def calling(calls, n):
    deltas = [{"index": i, "id": "call_178_%d_%d" % (n, i), "type": "function",
               "function": {"name": name, "arguments": json.dumps(args)}}
              for i, (name, args) in enumerate(calls)]
    return [{"choices": [{"delta": {"tool_calls": deltas}}]},
            {"choices": [{"delta": {}, "finish_reason": "tool_calls"}]}]

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send(b'{"object":"list","data":[{"id":"stub-model"}]}', "application/json")

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length") or 0)).decode()
        with open(log, "a") as f:
            f.write(body.replace("\n", " ") + "\n")
        messages = json.loads(body).get("messages", [])
        asked = [i for i, m in enumerate(messages) if m.get("role") == "user" and PROMPT in text(m)]
        rounds = sum(1 for m in messages[asked[-1]:] if m.get("role") == "assistant"
                     and m.get("tool_calls")) if asked else -1
        if rounds == 0:
            frames = calling([("read", {"file_path": notes}),
                              ("mcp__deepwiki__ask_question",
                               {"repoName": REPO, "question": "What does it do?"})], len(messages))
        elif rounds == 1:
            frames = calling([("mcp__deepwiki__read_wiki_structure", {"repoName": REPO}),
                              ("mcp__deepwiki__ask_question",
                               {"repoName": REPO, "question": "Is it maintained?"})], len(messages))
        elif rounds == 2:
            frames = calling([("bash", {"command": "pwd", "description": "Show the working directory"}),
                              ("mcp__deepwiki__ask_question",
                               {"repoName": "nope/nope", "question": "Is it there?"})], len(messages))
        else:
            time.sleep(5 if rounds == 3 else 0)
            frames = answer("Done: flaredantic tunnels a local port.")
        self.send(sse(frames), "text/event-stream")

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
PROVIDERS="$SMOKE_TMP/providers178.toml"
cat >"$PROVIDERS" <<EOF
[providers.stub]
name = "Stub"

[providers.stub.kwargs]
api_base = "http://127.0.0.1:$STUB_PORT/v1"
EOF
# No permission gate: the calls run unasked. NO_PROXY keeps a developer's
# proxy off the loopback.
ENV178="NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ${CFG_ENV_NOHIST/ ALTER_ZERO_VERBOSE=1/} ALTER_ZERO_PERMISSIONS=0 ALTER_ZERO_PROVIDERS_FILE=$PROVIDERS ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in"
case "$ENV178" in
*ALTER_ZERO_VERBOSE*) fail "the launch string still sets ALTER_ZERO_VERBOSE: $ENV178" ;;
esac

# connected SESSION — wait until the server's tools are offered: the /mcp
# list says it connected, and Esc brings the composer back.
connected() {
	type_text "$1" "/mcp"
	sleep "$SMOKE_TYPE_SETTLE"
	keys "$1" Enter
	wait_for 15 "$1" -F "deepwiki · ✔ connected · 2 tools" || fail "the MCP server never connected in $1"
	keys "$1" Escape
	wait_for 5 "$1" -E '^❯' || fail "/mcp did not close in $1"
}

launch -c "$WORK" "$S178" 110 44 "env -u ALTER_ZERO_VERBOSE $ENV178 $BIN_ABS"
connected "$S178"
submit "$S178" "smoke178 look"

# Round 1: the read and the slow question are the group's one cell, the row
# on the question — with its clock once it has run two seconds.
asked="$(wait_pane 15 "$S178" -F "$ASKED178")" ||
	fail "the open group's row never named the MCP call"
dump "captured pane (round 1 in the open group)" "$asked"
expect_has "$asked" -F "Calling Deepwiki, reading 1 file… (ctrl+o to expand)" "the open group does not count the MCP call beside the read"
for cell in "Calling Deepwiki… (ctrl+o" "Called Deepwiki (ctrl+o" "Read(notes.md)" "Waiting…"; do
	expect_lacks "$asked" -F "$cell" "a call in the group kept a cell of its own: $cell"
done
clocked="$(wait_pane 6 "$S178" -E 'What does it do\?"\) \([0-9]+s\)')" ||
	fail "the slow MCP call never wore its clock on the group's row"
dump "captured pane (the slow call's clock)" "$clocked"

# While the stub writes the reply: the command and the refused call counted,
# the row saying the refused call errored.
errored="$(wait_pane 20 "$S178" -F '  ⎿  Deepwiki - ask_question(repoName: "nope/nope", question: "Is it there?") (errored)')" ||
	fail "the row never said the failed MCP call errored"
dump "captured pane (rounds 2 and 3 in the open group)" "$errored"
expect_has "$errored" -F "Running 1 shell command, calling Deepwiki 4 times · 1 errored, reading 1 file… (ctrl+o to expand)" \
	"the open group does not count the command, every MCP call and the one that errored"
expect_lacks "$errored" -F "Repository not found" "the failed call's error reached the conversation"

settled="$(wait_settled 30 "$S178" -S -400 -- -F "Done: flaredantic tunnels a local port.")" ||
	fail "the turn never settled"
dump "captured pane + scrollback (the group closed by the reply)" "$settled"
expect_eq "$(grep -cF "$LINE178" <<<"$settled")" "1" "the run did not settle as exactly one line"
expect_eq "$(grep -cxF "$LINE178" <<<"$settled")" "1" "the settled line is not bullet-less at the edge"
for cell in "Called Deepwiki (ctrl+o" "Called Deepwiki 2 times" "Calling Deepwiki" "Read(notes.md)" "Bash(pwd)" \
	"Deepwiki - ask_question (MCP)(" "Repository not found"; do
	expect_lacks "$settled" -F "$cell" "the collapsed run left this on the screen: $cell"
done
group_line="$(grep -nF "$LINE178" <<<"$settled" | head -1 | cut -d: -f1)"
reply_line="$(grep -nF "Done: flaredantic tunnels" <<<"$settled" | head -1 | cut -d: -f1)"
if [ -z "$group_line" ] || [ -z "$reply_line" ] || [ "$group_line" -ge "$reply_line" ]; then
	fail "the group's line and the reply that closed it are out of order (rows ${group_line:-none}, ${reply_line:-none})"
fi

# Ctrl+O shows every call whole — the group is only what the conversation shows.
keys "$S178" C-o
wait_for 5 "$S178" -F "T R A N S C R I P T" || fail "Ctrl+O did not open the transcript"
keys "$S178" Home
sleep 0.4
top="$(pane "$S178")"
keys "$S178" End
sleep 0.4
bottom="$(pane "$S178")"
dump "the transcript, top" "$top"
dump "the transcript, bottom" "$bottom"
for cell in "Read(notes.md)" \
	'Deepwiki - ask_question (MCP)(repoName: "linuztx/flaredantic", question: "What does it do?")' \
	'Deepwiki - read_wiki_structure (MCP)(repoName: "linuztx/flaredantic")' \
	'Deepwiki - ask_question (MCP)(repoName: "linuztx/flaredantic", question: "Is it maintained?")' \
	"Bash(pwd)" \
	'Deepwiki - ask_question (MCP)(repoName: "nope/nope"' \
	"Repository not found: nope/nope"; do
	expect_has "$top
$bottom" -F "$cell" "Ctrl+O does not expand $cell"
done
keys "$S178" q
wait_for 5 "$S178" -E '^❯' || fail "q did not close the transcript"

# A resize rebuilds the conversation from history — the same one line.
tmux resize-window -t "$S178" -x 100 -y 44
sleep 1.0
resized="$(pane "$S178" -S -400)"
dump "captured pane + scrollback (after a resize rebuild)" "$resized"
expect_eq "$(grep -cxF "$LINE178" <<<"$resized")" "1" "the resize rebuild did not paint the group as its one line"
expect_lacks "$resized" -F "Called Deepwiki (ctrl+o" "the resize rebuild unfolded the group"

# What Verbose output shows of the same turn — each call its own look: round
# 1's MCP call its own line beside the read's cell, round 2's parallel run one
# line, the command its cell, the refused call its red cell.
expect_verbose() { # TITLE CAPTURE
	dump "$1" "$2"
	expect_eq "$(grep -cxF "Called Deepwiki (ctrl+o to expand)" <<<"$2")" "1" \
		"$1: round 1's MCP call does not have its own line"
	expect_eq "$(grep -cxF "Called Deepwiki 2 times (ctrl+o to expand)" <<<"$2")" "1" \
		"$1: round 2's parallel run is not one line"
	expect_has "$2" -F "Read(notes.md)" "$1: the read has no cell of its own"
	expect_has "$2" -F "● Bash(pwd)" "$1: the command has no cell of its own"
	expect_has "$2" -F '● Deepwiki - ask_question (MCP)(repoName: "nope/nope"' "$1: the refused call has no red cell"
	expect_lacks "$2" -F "$LINE178" "$1: the collapsed line is still on screen"
}

# /settings → Verbose output → on: the rebuild unfolds it at once.
type_text "$S178" "/settings"
sleep 0.3
keys "$S178" Enter
wait_for 3 "$S178" -F "Search by name or description" || fail "/settings did not open"
type_text "$S178" "verbose"
wait_pane 3 "$S178" -E "→ Verbose output +◯ off" >/dev/null ||
	fail "the Verbose output row does not read off in a session that never set it"
keys "$S178" Enter
wait_for 3 "$S178" -F "Verbose output: on" || fail "no 'Verbose output: on' toast after Enter"
keys "$S178" Escape
sleep 0.3
keys "$S178" Escape
sleep 1.0
expect_verbose "captured pane + scrollback (Verbose output turned on)" "$(pane "$S178" -S -400)"
keys "$S178" C-c
wait_gone 10 "$S178" || fail "the app did not quit on Ctrl+C"

# …and a session launched with it on commits the same as the turn runs:
# round 2's run held back until its batch ended, then one line.
S178V="${S}_mcpgroupsverbose"
launch -c "$WORK" "$S178V" 110 44 "env ALTER_ZERO_VERBOSE=1 $ENV178 $BIN_ABS"
connected "$S178V"
submit "$S178V" "smoke178 look"
verbose="$(wait_settled 40 "$S178V" -S -400 -- -F "Done: flaredantic tunnels a local port.")" ||
	fail "the verbose turn never settled"
expect_verbose "captured pane + scrollback (a session launched with Verbose output)" "$verbose"
keys "$S178V" C-c
wait_gone 10 "$S178V" || fail "the verbose app did not quit on Ctrl+C"
