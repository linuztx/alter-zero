#!/usr/bin/env bash
# Phase 179 — tool search loads a deferred tool and the next round offers it

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Tool search (docs/tools/tool-search.md): the rarely used built-in families and
# every MCP tool wait behind `toolsearch`, named in the reminder's listing,
# until the model loads them. Every other phase runs with
# ALTER_ZERO_TOOL_SEARCH=0 exported; these launches say `on` (defer whatever
# can wait), `off` and `auto` (the default) themselves.
#
# Against the real backend over a local OpenAI-compatible stub that records
# each request body, numbered as it arrives: a fresh turn's answer is a
# `toolsearch` call selecting `agentlist`, the round after its result a
# plain reply.
#   (a) on: the first request offers `toolsearch` but none of the deferred
#       tools — the task tools ride it, never deferred — and its reminder
#       lists them;
#   (b) the call's cell reads `ToolSearch(select:agentlist)` over
#       `Loaded 4 tools: agentsend, agentoutput, agentkill, agentlist`;
#   (c) the second request — the next round — offers the whole agent family
#       after the first request's tools, and carries the search's result;
#   (d) the /context page counts the listing as its own **Deferred tools**
#       row and says what stays out of every request;
#   (e) off: every tool rides the first request inline, with no
#       `toolsearch` and no listing;
#   (f) auto: the same, since the built-ins alone are far under auto's line
#       on the stub's 200k window.
S179="${S}_toolsearch"
T_LOG="$SMOKE_TMP/requests"
mkdir -p "$T_LOG"
T_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
python3 - "$T_PORT" "$T_LOG" <<'PY' &
import json, os, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

port, log = int(sys.argv[1]), sys.argv[2]
seen = {"requests": 0}

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith("/v1/models"):
            data = json.dumps({"data": [{"id": "stub-model", "context_length": 200000}]}).encode()
            self.send_response(200)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
        else:
            self.send_response(404)
            self.end_headers()

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("content-length") or 0))
        seen["requests"] += 1
        with open(os.path.join(log, f"{seen['requests']}.json"), "wb") as out:
            out.write(raw)
        body = json.loads(raw)
        # The round after a tool result answers; a fresh turn searches.
        messages = body.get("messages") or []
        answered = bool(messages) and messages[-1].get("role") == "tool"
        if answered:
            frames = [
                {"choices": [{"index": 0, "delta": {"content": "The agent tools are loaded."}}]},
                {"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]},
            ]
        else:
            call = {"index": 0, "id": f"call_{seen['requests']}", "type": "function",
                    "function": {"name": "toolsearch",
                                 "arguments": json.dumps({"query": "select:agentlist"})}}
            frames = [
                {"choices": [{"index": 0, "delta": {"tool_calls": [call]}}]},
                {"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]},
            ]
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        for frame in frames:
            self.wfile.write(f"data: {json.dumps(frame)}\n\n".encode())
        self.wfile.write(b"data: [DONE]\n\n")

    def log_message(self, *_args):
        pass

HTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
T_SERVER=$!
smoke_on_exit kill "$T_SERVER"
for _ in $(seq 1 30); do # wait for the stub to listen
	if python3 -c "import socket, sys; s = socket.socket(); s.settimeout(0.2); sys.exit(0 if s.connect_ex(('127.0.0.1', $T_PORT)) == 0 else 1)" 2>/dev/null; then
		break
	fi
	sleep 0.1
done
T_PROVIDERS="$SMOKE_TMP/providers.toml"
cat >"$T_PROVIDERS" <<TOML
[providers.stub]
name = "Stub"

[providers.stub.kwargs]
api_base = "http://127.0.0.1:$T_PORT/v1"
TOML
T_DIR="$(work_dir tools)"
# The suite exports 0 and spells it in CFG_ENV (lib.sh): these launches say on.
T_ENV="${CFG_ENV_NOHIST/ALTER_ZERO_TOOL_SEARCH=0/ALTER_ZERO_TOOL_SEARCH=on}"
T_APP="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $T_ENV ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS ALTER_ZERO_PROVIDERS_FILE=$T_PROVIDERS ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=smoke-179 $BIN_ABS"
case "$T_APP" in
*ALTER_ZERO_TOOL_SEARCH=0*) fail "the launch string still turns tool search off: $T_APP" ;;
esac

# t_tools FILE — the names of the tools a recorded request offered, one line.
t_tools() {
	python3 -c 'import json, sys; print(" ".join(t["function"]["name"] for t in json.load(open(sys.argv[1])).get("tools", [])))' "$1"
}
# t_seen — how many requests the stub has recorded so far.
t_seen() {
	find "$T_LOG" -name '*.json' | wc -l | tr -d ' '
}

# ---- (a)–(c) a turn that loads the agent tools ----
launch -c "$T_DIR" "$S179" 110 40 "$T_APP"
wait_for 10 "$S179" -F "stub-model · ~/tools" || fail "the stub provider's model never reached the footer"
submit "$S179" "plan the work"
done179="$(wait_pane 20 "$S179" -F "The agent tools are loaded.")" || {
	dump "the turn never answered" "$done179"
	fail "the turn that loads the agent tools never finished"
}
dump "captured pane (a turn that loaded the agent tools)" "$done179"
expect_has "$done179" -F "ToolSearch(select:agentlist)" "the toolsearch call has no cell"
expect_has "$done179" -F "Loaded 4 tools: agentsend, agentoutput, agentkill, agentlist" \
	"the cell does not say what the search loaded"
wait_file 5 "$T_LOG/2.json" -F '"messages"' || fail "the stub never saw the second round"
first="$(t_tools "$T_LOG/1.json")"
second="$(t_tools "$T_LOG/2.json")"
note "first request's tools: $first"
note "second request's tools: $second"
case " $first " in
*" toolsearch "*) ;;
*) fail "the first request does not offer toolsearch: $first" ;;
esac
case " $first " in
*" bashsend "* | *" agentsend "*) fail "a deferred tool rode the first request inline: $first" ;;
esac
case " $first " in
*" taskcreate "*) ;;
*) fail "the task tools did not ride the first request: $first" ;;
esac
expect_file_has "$T_LOG/1.json" -F "The following deferred tools are available through toolsearch." \
	"the first request's reminder does not list the deferred tools"
expect_file_has "$T_LOG/1.json" -F "agentsend, agentoutput, agentkill, agentlist: message, check on" \
	"the listing does not name the agent family"
expect_eq "$second" "$first agentsend agentoutput agentkill agentlist" \
	"the second request does not offer exactly the loaded family after the first one's tools"
expect_file_has "$T_LOG/2.json" -F "Loaded: agentsend, agentoutput, agentkill, agentlist" \
	"the second request does not carry the search's result"

# ---- (d) the /context page counts the listing and what it holds back ----
submit "$S179" "/context"
wait_for 5 "$S179" -F "Context usage" || fail "/context did not open"
picked=""
for _ in 1 2 3 4 5 6 7 8 9 10 11 12; do
	if pane_has "$S179" -F "❯ ■ Deferred tools "; then
		picked="$(pane "$S179")"
		break
	fi
	keys "$S179" Down
	sleep 0.2
done
[ -n "$picked" ] || {
	dump "↓ never reached Deferred tools" "$(pane "$S179")"
	fail "the /context page has no Deferred tools row"
}
dump "captured pane (/context on Deferred tools)" "$picked"
expect_has "$picked" -E "Deferred tools · [0-9]+ tools" "the Deferred tools detail does not count the tools"
expect_has "$picked" -F "stay out of every request" "the detail does not say what tool search holds back"
keys "$S179" Escape
wait_for 5 "$S179" -F "stub-model · ~/tools" || fail "Esc did not close /context"
submit "$S179" "/quit"
wait_gone 10 "$S179" || fail "/quit did not exit"

# ---- (e)–(f) off, and auto over a set this small: every tool inline ----
for mode in off auto; do
	T_MODE="${T_APP/ALTER_ZERO_TOOL_SEARCH=on/ALTER_ZERO_TOOL_SEARCH=$mode}"
	next="$(($(t_seen) + 1))"
	launch -c "$T_DIR" "$S179" 110 40 "$T_MODE"
	wait_for 10 "$S179" -F "stub-model · ~/tools" || fail "the stub provider's model never reached the footer ($mode)"
	submit "$S179" "plan the work"
	wait_file 15 "$T_LOG/$next.json" -F '"messages"' || fail "the stub never saw a request with tool search $mode"
	inline="$(t_tools "$T_LOG/$next.json")"
	note "tool search $mode — first request's tools: $inline"
	case " $inline " in
	*" toolsearch "*) fail "toolsearch is offered with tool search $mode: $inline" ;;
	esac
	case " $inline " in
	*" agentsend "*) ;;
	*) fail "with tool search $mode the agent companions are not inline: $inline" ;;
	esac
	expect_file_lacks "$T_LOG/$next.json" -F "The following deferred tools are available through toolsearch." \
		"the listing rides a request with tool search $mode"
	submit "$S179" "/quit"
	wait_gone 10 "$S179" || fail "/quit did not exit ($mode)"
done

smoke_finish
