#!/usr/bin/env bash
# scripts/text_layout.sh — the idle text layout's tooling (docs/performance/text-layout.md).
#
#   scripts/text_layout.sh profile [--idle SECS] [--no-build] [--names DIR]
#       Rewrite layout/idle-functions.txt (idle-functions-legacy.txt for
#       legacy symbols) from what an idle session runs:
#       build the release and the dist binary, run each idle under
#       valgrind's callgrind in every scenario below, and list what each
#       executed, one group a scenario. Build again afterwards and the
#       linker gathers the new list. --names keeps the raw lists of
#       executed symbols in DIR.
#   scripts/text_layout.sh check [--idle SECS] [--first-run | --plugins | --mcp] BINARY...
#       What an idle session of each binary runs that the lists don't have,
#       by name. Fails when there is any: take the profile again.
#   scripts/text_layout.sh measure [--runs N] [--settle SECS] [--first-run | --plugins | --mcp |
#                                  --config-home DIR [--env KEY=VALUE]...] BINARY...
#       Each binary's resident memory at rest — launched, nothing typed —
#       freshly written and read back from disk, beside its idle section,
#       and how much of its code is resident outside that section.
#       A configured session unless another scenario is named; --config-home
#       starts from a copy of DIR instead (--env adds to the environment).
#   scripts/text_layout.sh section BINARY...
#       The idle section's size beside the rest of the code.
#
# The scenarios, each a config home the binary under test makes for itself by
# being driven through a short session, so no file here is in a format this
# script knows:
#
#   a configured session   the state nearly every session is in: a provider
#                          signed in to and a model chosen, a turn taken, a
#                          theme, a setting and a permission mode changed, in
#                          a git checkout with an AGENTS.md
#   a first run            an empty config home, the offline demo backend
#   with plugins           the configured session with a plugin on that
#                          brings a skill, a command, an agent and a hook
#   with mcp servers       the configured session with four MCP servers
#                          connected: one it starts, and three over HTTPS,
#                          signed in to, open to anyone and with a key
#
# Nothing leaves the machine. Every launch is in a private tmux server, in an
# environment holding nothing but PATH, TERM and what is set below; the
# provider is a stub on the loopback, which also stands in for the telemetry
# collector and the release page, so the first launch's daily ping and update
# check land there and the launches that are measured find both done for the
# day — as a session that is not the day's first does.
#
# Needs tmux, python3 and binutils (nm, readelf); `profile` and `check` need
# valgrind, and the MCP servers openssl for their certificates.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LIST="$ROOT/layout/idle-functions.txt"
SECTION=".text.idle"

die() {
	printf 'text_layout: %s\n' "$*" >&2
	exit 1
}
need() {
	local tool
	for tool in "$@"; do
		command -v "$tool" >/dev/null 2>&1 || die "$tool is needed and is not on PATH"
	done
}

WORK=""
SOCK="az-layout-$$"
# What stands in for the network, to be stopped with the fixture.
STUBS=()
STUB_PORT=""
# Variables `measure --env` adds to every launch, and those of the scenario.
EXTRA_ENV=()
SCENARIO_ENV=()
# What tells, once a session has been looked at, that it was in the state its
# scenario is of.
PROOF=:
stop_stubs() {
	[ ${#STUBS[@]} = 0 ] || kill "${STUBS[@]}" 2>/dev/null || true
	STUBS=()
}
cleanup() {
	tmux -L "$SOCK" kill-server 2>/dev/null || true
	# tmux leaves a dead server's socket behind.
	rm -f "${TMUX_TMPDIR:-/tmp}/tmux-$(id -u)/$SOCK"
	stop_stubs
	[ -z "$WORK" ] || rm -rf "$WORK"
}
trap cleanup EXIT

# ---------------------------------------------------------------------------
# The fixture: a home, a config home, a project, a stub on the loopback.
# ---------------------------------------------------------------------------

free_port() {
	python3 -I -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'
}
# listens PORT — wait for the stub just started to answer there.
listens() {
	local i
	for i in $(seq 1 50); do
		if python3 -I -c "import socket, sys; s = socket.socket(); s.settimeout(0.2); sys.exit(0 if s.connect_ex(('127.0.0.1', $1)) == 0 else 1)" 2>/dev/null; then
			return 0
		fi
		sleep 0.1
	done
	return 1
}

# One process for everything a session would reach over the network: an
# OpenAI-compatible provider listing one model and streaming one reply, the
# telemetry collector (any other POST: 204) and the release page (a HEAD of
# /releases/latest redirects to the running version's tag: nothing newer).
start_stub() {
	local version="$1"
	STUB_PORT="$(free_port)"
	python3 -I - "$STUB_PORT" "$version" <<'PY' &
import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

port, version = int(sys.argv[1]), sys.argv[2]
# A record the listing's readers learn everything from, so nothing is left
# for a startup probe to ask: the window, that it sees images, no reasoning.
MODELS = {
    "data": [
        {
            "id": "layout-model",
            "context_length": 200000,
            "architecture": {"input_modalities": ["text", "image"]},
            "supported_parameters": ["tools"],
        }
    ]
}
REPLY = [
    {"choices": [{"index": 0, "delta": {"content": "Stub reply."}}]},
    {"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]},
]


class Stub(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def answer(self, code, body=b"", headers=()):
        self.send_response(code)
        for name, value in headers:
            self.send_header(name, value)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        if body and self.command != "HEAD":
            self.wfile.write(body)

    def do_HEAD(self):
        if self.path.rstrip("/").endswith("/releases/latest"):
            self.answer(302, headers=[("location", f"/releases/tag/v{version}")])
        else:
            self.answer(200)

    def do_GET(self):
        if self.path.startswith("/v1/models"):
            body = json.dumps(MODELS).encode()
            self.answer(200, body, [("content-type", "application/json")])
        else:
            self.answer(404)

    def do_POST(self):
        self.rfile.read(int(self.headers.get("content-length") or 0))
        if self.path.startswith("/v1/chat"):
            frames = "".join(f"data: {json.dumps(frame)}\n\n" for frame in REPLY)
            body = (frames + "data: [DONE]\n\n").encode()
            self.answer(200, body, [("content-type", "text/event-stream")])
        else:
            self.answer(204)

    def log_message(self, *_args):
        pass


ThreadingHTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
	STUBS+=("$!")
	listens "$STUB_PORT" || die "the stub provider did not start"
}

# A fresh fixture for BINARY: an empty home and config home, a project that
# is a git checkout with an AGENTS.md, and the stub.
fixture() {
	local bin="$1" version
	tmux -L "$SOCK" kill-server 2>/dev/null || true
	stop_stubs
	SCENARIO_ENV=()
	PROOF=:
	[ -z "$WORK" ] || rm -rf "$WORK"
	WORK="$(mktemp -d)"
	mkdir -p "$WORK/home" "$WORK/cfg" "$WORK/bin" "$WORK/proj/.git"
	printf '# Project\n\nA small project. Keep changes small and run the tests.\n' >"$WORK/proj/AGENTS.md"
	version="$("$bin" --version 2>/dev/null | awk '{ print $NF }')"
	start_stub "${version:-0.0.0}"
}

# The sanitized environment, as `env -i` words.
session_env() {
	printf '%s\n' \
		"PATH=$PATH" "TERM=xterm-256color" "LANG=C.UTF-8" "HOME=$WORK/home" \
		"ALTER_ZERO_CONFIG_DIR=$WORK/cfg" "ALTER_ZERO_SESSIONS_DIR=$WORK/sessions" \
		"ALTER_ZERO_TELEMETRY_URL=http://127.0.0.1:$STUB_PORT/ping" \
		"ALTER_ZERO_UPDATE_URL=http://127.0.0.1:$STUB_PORT" \
		"NO_PROXY=127.0.0.1,localhost" "no_proxy=127.0.0.1,localhost" \
		"${SCENARIO_ENV[@]}" "${EXTRA_ENV[@]}"
}

# launch COMMAND... — the command in a new 120x40 pane of the private server,
# in the project directory and the sanitized environment.
launch() {
	local cmd="exec env -i" word
	while IFS= read -r word; do
		[ -z "$word" ] || cmd+=" $(printf '%q' "$word")"
	done < <(session_env)
	for word in "$@"; do
		cmd+=" $(printf '%q' "$word")"
	done
	tmux -L "$SOCK" new-session -d -x 120 -y 40 -c "$WORK/proj" "$cmd" 2>/dev/null ||
		{
			sleep 1
			tmux -L "$SOCK" new-session -d -x 120 -y 40 -c "$WORK/proj" "$cmd"
		}
}
# Run COMMAND... to its end in the same environment, outside tmux.
run_plain() {
	local words=() word
	while IFS= read -r word; do
		[ -z "$word" ] || words+=("$word")
	done < <(session_env)
	(cd "$WORK/proj" && env -i "${words[@]}" "$@")
}
# Take the server down and wait until it is gone: a launch that follows too
# closely finds the old server still leaving ("server exited unexpectedly").
stop() {
	local i
	tmux -L "$SOCK" kill-server 2>/dev/null || true
	for i in $(seq 1 50); do
		tmux -L "$SOCK" list-sessions >/dev/null 2>&1 || break
		sleep 0.1
	done
	sleep 0.3
}
screen() { tmux -L "$SOCK" capture-pane -p 2>/dev/null || true; }
# wait_screen ERE [SECONDS] — until the pane shows it.
wait_screen() {
	local pattern="$1" limit="${2:-30}" i
	for i in $(seq 1 $((limit * 5))); do
		if screen | grep -Eq -- "$pattern"; then
			return 0
		fi
		sleep 0.2
	done
	screen | tail -12 >&2
	die "the session never showed: $pattern"
}
type_text() {
	tmux -L "$SOCK" send-keys -l "$1"
	sleep 0.3
}
press() {
	tmux -L "$SOCK" send-keys "$@"
	sleep 0.3
}
# Ctrl+C on an empty composer quits; wait for the pane to go.
quit_session() {
	local i
	press C-c
	for i in $(seq 1 50); do
		tmux -L "$SOCK" list-sessions >/dev/null 2>&1 || break
		sleep 0.1
	done
	stop
}
# The pid running BINARY under the pane (the pane's own process, or a child).
app_pid() {
	local bin="$1" pane p
	pane="$(tmux -L "$SOCK" list-panes -a -F '#{pane_pid}' | head -1)"
	for p in "$pane" $(pgrep -P "$pane" 2>/dev/null || true); do
		if [ "$(readlink "/proc/$p/exe" 2>/dev/null)" = "$bin" ]; then
			printf '%s\n' "$p"
			return 0
		fi
	done
	return 1
}

# ---------------------------------------------------------------------------
# The scenarios: each leaves the fixture's config home as its sessions find it.
# ---------------------------------------------------------------------------

# A first run: one plain launch, so the launches that count are ordinary
# ones — the first writes the built-in agents and skills into the config
# home, shows the telemetry notice and makes the day's ping and update check.
scenario_first_run() {
	launch "$1"
	wait_screen "Alter Zero" 60
	sleep 3
	quit_session
}

# A configured session: a provider with a key, a model chosen from its
# listing, a turn taken, a theme, a setting and a permission mode changed.
scenario_configured() {
	local bin="$1"
	cat >"$WORK/cfg/providers.toml" <<TOML
[providers.layout]
name = "Layout"
api_key_env = "LAYOUT_API_KEY"

[providers.layout.kwargs]
api_base = "http://127.0.0.1:$STUB_PORT/v1"
TOML
	printf 'LAYOUT_API_KEY=layout\n' >"$WORK/cfg/.env"
	launch "$bin"
	wait_screen "Alter Zero" 60
	type_text "/model"
	press Enter
	wait_screen "layout-model" 30
	press Enter
	# The footer names the model once the session runs on it, at the row's
	# two-column inset, where no picker row starts: behind the row's `◆`, or
	# bare in a build from before the mark, then the gap before the gauge, the
	# row's end, or the ` · ` of the one-row footer before that. Any of those
	# builds can then be measured as a baseline.
	wait_screen "^  (◆ )?layout-model( {2,}| ·|$)" 30
	type_text "hello"
	press Enter
	wait_screen "Stub reply" 60
	# The turn is over, behind its `✻`, or bare in a build from before the mark.
	wait_screen "^(✻ )?[A-Z][a-z]+ for [0-9]+s" 60
	type_text "/theme"
	press Enter
	wait_screen "Select theme" 20
	press Down
	press Enter
	type_text "/settings"
	press Enter
	wait_screen "Settings" 20
	press Down
	press Enter
	press Escape
	press BTab
	sleep 0.5
	quit_session
	[ -s "$WORK/cfg/config.json" ] || die "the session saved no model selection"
}

# With plugins: the configured session, plus a plugin from a folder
# marketplace that brings one of each thing a plugin can bring without
# starting a process — and its hook trusted in the review, as a plugin a
# user has had for a while is.
scenario_plugins() {
	local bin="$1" market="$WORK/market"
	scenario_configured "$bin"
	mkdir -p "$market/.claude-plugin" "$market/plugins/hello/.claude-plugin" \
		"$market/plugins/hello/skills/greet" "$market/plugins/hello/commands" \
		"$market/plugins/hello/agents" "$market/plugins/hello/hooks"
	cat >"$market/.claude-plugin/marketplace.json" <<'JSON'
{"name": "layout-market", "owner": {"name": "layout"},
 "plugins": [{"name": "hello", "source": "./plugins/hello", "description": "Says hello"}]}
JSON
	printf '{"name": "hello", "version": "1.0.0", "description": "Says hello"}\n' \
		>"$market/plugins/hello/.claude-plugin/plugin.json"
	printf -- '---\nname: greet\ndescription: Greets\n---\nSay hello.\n' \
		>"$market/plugins/hello/skills/greet/SKILL.md"
	printf -- '---\ndescription: Says hi\n---\nSay hi.\n' >"$market/plugins/hello/commands/hi.md"
	printf -- '---\nname: helper\ndescription: Helps\n---\nHelp.\n' >"$market/plugins/hello/agents/helper.md"
	printf '{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "true"}]}]}}\n' \
		>"$market/plugins/hello/hooks/hooks.json"
	run_plain "$bin" plugin marketplace add "$market" >/dev/null ||
		die "this binary has no plugin commands (measure it without --plugins)"
	run_plain "$bin" plugin install hello@layout-market >/dev/null
	# The review asks about the new hook on the next launch: trust it.
	launch "$bin"
	wait_screen "new hook" 60
	press Enter
	sleep 1
	quit_session
}

# The certificates of a remote server: its own, the authority's that signed
# it and the root's that signed that one, each with a key of another kind, as
# in the chains real servers send. The sessions trust the root.
certificates() {
	local dir="$1"
	mkdir -p "$dir"
	openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=layout root" \
		-keyout "$dir/root.key" -out "$dir/root.pem"
	certificate "$dir" authority P-384 root "basicConstraints=critical,CA:TRUE"
	certificate "$dir" server P-256 authority "subjectAltName=DNS:localhost"
	cat "$dir/server.pem" "$dir/authority.pem" >"$dir/chain.pem"
}
# certificate DIR NAME CURVE SIGNER EXTENSION
certificate() {
	printf '%s\n' "$5" >"$1/$2.ext"
	openssl req -newkey ec -pkeyopt "ec_paramgen_curve:$3" -nodes -subj "/CN=layout $2" \
		-keyout "$1/$2.key" -out "$1/$2.csr"
	openssl x509 -req -in "$1/$2.csr" -CA "$1/$4.pem" -CAkey "$1/$4.key" -CAcreateserial \
		-days 2 -extfile "$1/$2.ext" -out "$1/$2.pem"
}

# With MCP servers: the configured session, plus one server it starts and
# three it reaches over HTTPS: one the user has signed in to, whose token has
# run out since, one open to anyone, and one with a key in its config. Between
# them they have more tools than a request takes along, so the session keeps
# the catalog it searches, and one prompt and one resource each.
scenario_mcp() {
	local bin="$1" server="$WORK/mcp-server.py" port
	command -v openssl >/dev/null 2>&1 || die "openssl is needed for the MCP servers' certificates"
	scenario_configured "$bin"
	certificates "$WORK/tls" 2>"$WORK/tls.log" || die "no certificates: $(tail -3 "$WORK/tls.log")"
	cat >"$server" <<'PY'
import json
import ssl
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

TOOLS = [
    {
        "name": f"tool_{i:02}",
        "description": f"Does thing number {i} to a repository. Use it when the user asks about item {i}.",
        "inputSchema": {
            "$schema": "http://json-schema.org/draft-07/schema#",
            "type": "object",
            "properties": {
                "owner": {"type": "string", "description": "Repository owner, an account or an organization"},
                "repo": {"type": "string", "description": "Repository name, without the .git suffix"},
                "query": {"type": "string", "description": "What to look for, in the search syntax of the site"},
                "page": {"type": "number", "description": "Page number for pagination (min 1)", "minimum": 1},
                "state": {"type": "string", "enum": ["open", "closed", "all"], "description": "Which state to filter by"},
                "labels": {"type": "array", "items": {"type": "string"}, "description": "Labels to filter by"},
            },
            "required": ["owner", "repo"],
            "additionalProperties": False,
        },
    }
    for i in range(30)
]
LISTS = {
    "tools/list": {"tools": TOOLS},
    "prompts/list": {
        "prompts": [
            {
                "name": "summary",
                "description": "Writes a summary",
                "arguments": [{"name": "topic", "required": True}],
            }
        ]
    },
    "resources/list": {
        "resources": [{"uri": "file:///docs/a.md", "name": "a.md", "mimeType": "text/markdown"}]
    },
    "resources/templates/list": {
        "resourceTemplates": [{"uriTemplate": "file:///docs/{name}", "name": "Docs"}]
    },
}
OFFERS = {kind: {"listChanged": True} for kind in ("tools", "prompts", "resources")}
INFO = {"name": "layout", "version": "1.0.0"}
ADVICE = "Look a repository up before you change anything in it."
TOKEN = "layout"


def answer(asked, modern):
    method = asked["method"]
    if method in LISTS:
        result = LISTS[method]
    elif modern and method == "server/discover":
        result = {
            "supportedVersions": ["2026-07-28"],
            "capabilities": OFFERS,
            "instructions": ADVICE,
            "_meta": {"io.modelcontextprotocol/serverInfo": INFO},
        }
    elif not modern and method == "initialize":
        result = {
            "protocolVersion": asked["params"]["protocolVersion"],
            "capabilities": OFFERS,
            "instructions": ADVICE,
            "serverInfo": INFO,
        }
    else:
        error = {"code": -32601, "message": "Method not found"}
        return {"jsonrpc": "2.0", "id": asked["id"], "error": error}
    if modern:
        result = {"resultType": "complete", **result}
    return {"jsonrpc": "2.0", "id": asked["id"], "result": result}


class Remote(BaseHTTPRequestHandler):
    """Three servers: /mcp speaks today's protocol, /older the one before, in
    events, and /keyed the same in plain answers. All but /older want TOKEN,
    which /token hands out for a second at a time."""

    protocol_version = "HTTP/1.1"

    def do_GET(self):
        self.listen() if self.path == "/older" else self.reply(405)

    def do_POST(self):
        body = self.rfile.read(int(self.headers["content-length"]))
        if self.path == "/token":
            grant = {"access_token": TOKEN, "token_type": "Bearer", "expires_in": 1}
            return self.reply(200, json.dumps(grant), "application/json")
        if self.path != "/older" and self.headers["authorization"] != f"Bearer {TOKEN}":
            return self.reply(401)
        asked = json.loads(body)
        if "id" not in asked:
            self.reply(202)
        elif asked["method"] == "subscriptions/listen":
            self.listen()
        elif self.path == "/older":
            self.stream()
            self.chunk(f"event: message\ndata: {json.dumps(answer(asked, False))}\n\n")
            self.chunk("")
        else:
            said = answer(asked, self.path == "/mcp")
            self.reply(200, json.dumps(said), "application/json")

    def head(self, status, kind, length, value):
        self.send_response(status)
        self.send_header("content-type", kind)
        self.send_header(length, value)
        if self.path == "/older":
            self.send_header("mcp-session-id", "layout")
        self.end_headers()

    def reply(self, status, body="", kind="text/plain"):
        self.head(status, kind, "content-length", str(len(body)))
        self.wfile.write(body.encode())

    def stream(self):
        self.head(200, "text/event-stream", "transfer-encoding", "chunked")

    def chunk(self, text):
        self.wfile.write(f"{len(text):x}\r\n{text}\r\n".encode())

    def listen(self):
        """The stream a server says its changes on: open, and quiet."""
        self.stream()
        while True:
            self.chunk(": still here\n\n")
            time.sleep(15)

    def log_message(self, *_args):
        pass


if len(sys.argv) > 1:
    port, chain, key = sys.argv[1:]
    server = ThreadingHTTPServer(("127.0.0.1", int(port)), Remote)
    server.daemon_threads = True
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(chain, key)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    server.serve_forever()
for line in sys.stdin:
    asked = json.loads(line)
    if "id" in asked:
        print(json.dumps(answer(asked, False)), flush=True)
PY
	port="$(free_port)"
	# All it would say is that a session it was serving is gone.
	python3 -I "$server" "$port" "$WORK/tls/chain.pem" "$WORK/tls/server.key" 2>/dev/null &
	STUBS+=("$!")
	listens "$port" || die "the stub MCP server did not start"
	SCENARIO_ENV=("SSL_CERT_FILE=$WORK/tls/root.pem")
	run_plain "$bin" mcp add local -e LOG_LEVEL=info -- python3 -I "$server" >/dev/null ||
		die "this binary has no mcp commands (measure it without --mcp)"
	run_plain "$bin" mcp add remote --url "https://localhost:$port/mcp" >/dev/null
	cat >"$WORK/cfg/mcp-auth.json" <<JSON
{"servers": {"https://localhost:$port/mcp": {"access_token": "old", "refresh_token": "layout",
  "expires_at": 1, "client_id": "layout", "token_endpoint": "https://localhost:$port/token"}}}
JSON
	run_plain "$bin" mcp add older --url "https://localhost:$port/older" >/dev/null
	run_plain "$bin" mcp add keyed --url "https://localhost:$port/keyed" \
		-H "Authorization: Bearer layout" >/dev/null
	PROOF=servers_connected
	launch "$bin"
	wait_screen "Alter Zero" 60
	servers_connected
	press Escape
	quit_session
}
servers_connected() {
	local name
	type_text "/mcp"
	press Enter
	for name in local remote older keyed; do
		wait_screen "$name · ✔ connected · 30 tools" 60
	done
}

# scenario NAME BINARY — a fresh fixture left as that scenario's sessions find it.
scenario() {
	local name="$1" bin="$2"
	fixture "$bin"
	case "$name" in
	configured) scenario_configured "$bin" ;;
	first-run) scenario_first_run "$bin" ;;
	plugins) scenario_plugins "$bin" ;;
	mcp) scenario_mcp "$bin" ;;
	*) die "no scenario named $name" ;;
	esac
}

# ---------------------------------------------------------------------------
# profile
# ---------------------------------------------------------------------------

# executed BINARY IDLE_SECS OUT — every function an idle session of BINARY
# executes in the fixture as it stands, by its raw symbol name, one a line.
executed() {
	local bin="$1" idle="$2" out="$3" pid
	launch valgrind --tool=callgrind --demangle=no --dump-instr=no --collect-jumps=no \
		"--callgrind-out-file=$WORK/callgrind.out" "$bin"
	wait_screen "Alter Zero" 300
	sleep "$idle"
	# The pane became valgrind, which is where the session runs. A search by
	# command line finds the tmux server first: it was told the same words.
	pid="$(tmux -L "$SOCK" list-panes -a -F '#{pane_pid}' | head -1)"
	callgrind_control -d "$pid" >/dev/null 2>&1 || true
	# The first dump is numbered. What the session runs from here on goes to
	# another, which nobody reads.
	[ -s "$WORK/callgrind.out.1" ] || die "callgrind dumped nothing for $bin"
	"$PROOF"
	stop
	python3 -I -c '
import re, sys
names, ids = set(), {}
for line in sys.stdin:
    m = re.match(r"^c?fn=\((\d+)\)(?: (.*))?$", line.rstrip("\n"))
    if m:
        number, name = m.group(1), m.group(2)
        if name:
            ids[number] = name
        names.add(ids.get(number, ""))
names.discard("")
print("\n".join(sorted(names)))
' <"$WORK/callgrind.out.1" >"$out"
	rm -f "$WORK"/callgrind.out*
}

# lists write|check RUN... — what the sessions of each RUN executed, against
# the list for the names its binary has: write that list, or name what it
# lacks and fail when that is anything. A RUN is SCENARIO:NAMES:BINARY.
lists() {
	local mode="$1"
	shift
	python3 -I - "$mode" "$LIST" "$@" <<'PY'
import re
import shutil
import subprocess
import sys

HEADER = """\
# The functions an idle session runs (docs/performance/text-layout.md): build.rs has
# the linker put them side by side, so the code a session keeps in memory is
# what it runs and not whatever the default order left beside it.
#
# A [group] is one run of code, in this order: what a configured session
# runs, then what only a first run adds, then what a session with plugins
# adds, then one with MCP servers. One symbol pattern a line, sorted within
# its group. A v0 name keeps its type arguments; a legacy name keeps its
# path. `*` covers build details.
#
# Written by scripts/text_layout.sh profile from idle sessions of the
# release and the dist build — take it again there, never edit it by hand.
"""

# The groups, in the order the linker lays them out, each named after the
# scenario whose sessions run it.
GROUPS = [
    ("configured", "a configured session"),
    ("first-run", "a first run"),
    ("plugins", "with plugins"),
    ("mcp", "with mcp servers"),
]

# A legacy-mangled Rust symbol: `_ZN{path}17h{16 hex}E`, and after it
# whatever a local symbol gained on the way (`.llvm.123`, `.6455`).
LEGACY = re.compile(r"^(_ZN.*17h)[0-9a-f]{16}E(?:\.[A-Za-z0-9_.]+)?$")
# What build.rs takes a pattern to be made of.
PATTERN = re.compile(r"^[A-Za-z0-9_$.*]+$")


def pattern(name):
    """The name with what moves between builds left to a `*`."""
    legacy = LEGACY.match(name)
    if legacy:
        return legacy.group(1) + "*"
    if name.startswith("_R"):
        # Keep the type arguments. Crate hashes can change length, moving
        # v0's base-62 backreferences to earlier parts of the same name.
        # A local LLVM suffix (.llvm.123, .6455) can change or disappear.
        stem = re.sub(r"Cs[0-9A-Za-z]+_", "Cs*_", name.split(".", 1)[0])
        return re.sub(r"B[0-9A-Za-z]{1,2}_", "B*_", stem) + "*"
    return name


BODIES = {}


def functions(binary):
    """Group the binary's own names by (address, size), counting shared code once."""
    if binary not in BODIES:
        out = subprocess.run(
            ["nm", "--defined-only", "-S", binary], capture_output=True, text=True, check=True
        ).stdout
        bodies = {}
        for row in (line.split() for line in out.splitlines()):
            if len(row) == 4 and row[2] in "tTwW":
                bodies.setdefault((row[0], int(row[1], 16)), set()).add(row[3])
        BODIES[binary] = bodies
    return BODIES[binary]


def executed(run):
    """Its scenario, its binary, and which of the binary's bodies it ran."""
    scenario, names, binary = run.split(":", 2)
    ran = {line.strip() for line in open(names) if line.strip()}
    # LLVM can fold identical functions together. Callgrind sees one name,
    # but the input section may be named after any alias of the same body.
    own = [body for body, aliases in functions(binary).items() if not aliases.isdisjoint(ran)]
    if not own:
        sys.exit(f"{binary}, {scenario}: ran nothing of its own: the profile did not work")
    return scenario, binary, len(ran), own


def list_for(binaries):
    """The list of the names the binaries were built with."""
    # Inspect the actual binaries, not this shell's flags (--no-build). Even
    # legacy builds have v0 allocator shims; look at this crate's own names.
    formats = {any(n.startswith("_R") and "10alter_zero" in n
                   for aliases in functions(binary).values() for n in aliases)
               for binary in binaries}
    if len(formats) != 1:
        sys.exit("release and dist use different mangling; rebuild both before profiling")
    v0 = sys.argv[2]
    return v0 if formats.pop() else v0.removesuffix(".txt") + "-legacy.txt"


def write(runs):
    ran_by = {key: set() for key, _ in GROUPS}
    for scenario, binary, ran, own in runs:
        defined = functions(binary)
        usable = {pattern(name) for body in own for name in defined[body]}
        usable = {p for p in usable if PATTERN.fullmatch(p)}
        # Estimate from normalized names: legacy patterns include a generic
        # function's whole family, v0 normally only copies of the same instance.
        taken = sum(size for (_, size), aliases in defined.items()
                    if any(pattern(name) in usable for name in aliases))
        print(
            f"{binary}, {scenario}: ran {ran} functions, {len(own)} its own"
            f" ({sum(size for _, size in own) // 1024} kB);"
            f" {len(usable)} patterns, which take {taken // 1024} kB of it",
            file=sys.stderr,
        )
        ran_by[scenario] |= usable

    listed, groups = set(), []
    for key, title in GROUPS:
        fresh = sorted(ran_by[key] - listed)
        listed |= set(fresh)
        groups.append((title, fresh))
    if len(groups[0][1]) < 500:
        sys.exit(f"only {len(groups[0][1])} functions found: the profile did not work")
    path = list_for({binary for _, binary, _, _ in runs})
    print(f"writing {path}", file=sys.stderr)
    with open(path, "w") as out:
        out.write(HEADER)
        for title, patterns in groups:
            out.write(f"[{title}]\n" + "".join(f"{p}\n" for p in patterns))
    for title, patterns in groups:
        print(f"[{title}]: {len(patterns)} functions", file=sys.stderr)


def readable(names):
    """The names as their source has them, where a demangler is at hand."""
    if not shutil.which("c++filt"):
        return names
    out = subprocess.run(["c++filt"], input="\n".join(names), capture_output=True, text=True)
    return out.stdout.splitlines() if out.returncode == 0 else names


def check(runs):
    stale = False
    for scenario, binary, _, own in runs:
        path = list_for({binary})
        listed = {line.strip() for line in open(path)}
        defined = functions(binary)
        missing = sorted(
            (min(defined[body]), body[1])
            for body in own
            if not any(pattern(name) in listed for name in defined[body])
        )
        size = sum(size for _, size in missing)
        print(
            f"{binary}, {scenario}: ran {len(own)} functions of its own,"
            f" {len(missing)} of them not in {path} ({size} bytes)"
        )
        for (_, size), name in zip(missing, readable([name for name, _ in missing])):
            print(f"  {size:>6}  {name}")
        stale |= bool(missing)
    if stale:
        sys.exit("take the profile again (scripts/text_layout.sh profile) and build with it")


{"write": write, "check": check}[sys.argv[1]]([executed(run) for run in sys.argv[3:]])
PY
}

cmd_profile() {
	local idle=150 build=1 keep=""
	while [ $# -gt 0 ]; do
		case "$1" in
		--idle)
			idle="${2:?--idle takes seconds}"
			shift 2
			;;
		--no-build)
			build=0
			shift
			;;
		--names)
			keep="${2:?--names takes a directory}"
			shift 2
			;;
		*) die "profile: unknown argument '$1'" ;;
		esac
	done
	need tmux python3 nm valgrind callgrind_control
	local target="${CARGO_TARGET_DIR:-$ROOT/target}"
	local names
	if [ -n "$keep" ]; then
		mkdir -p "$keep"
		names="$(cd "$keep" && pwd)"
	else
		names="$(mktemp -d)"
	fi
	local profile bin name secs looks look runs=()
	for profile in release dist; do
		bin="$target/$profile/alter-zero"
		if [ "$build" = 1 ]; then
			printf 'building the %s binary\n' "$profile" >&2
			(cd "$ROOT" && cargo build --profile "$profile" --bin alter-zero)
		fi
		[ -x "$bin" ] || die "$bin is not built (drop --no-build)"
		bin="$(readlink -f "$bin")"
		# Two sessions are watched for longer than the rest: the configured
		# one, for the banner mascot's nap, which every scenario would run the
		# same, and one with servers, which closes its unused connections
		# after 90 seconds. Two more with servers are looked at, since some of
		# what they run hangs on which of their threads gets there first.
		for name in configured first-run plugins mcp; do
			looks=1
			[ "$name" != mcp ] || looks=3
			scenario "$name" "$bin"
			for look in $(seq "$looks"); do
				secs=30
				case "$name $look" in
				"configured 1" | "mcp 1") secs="$idle" ;;
				esac
				printf 'profiling the %s binary, %s, idle for %ss (%s of %s)\n' \
					"$profile" "$name" "$secs" "$look" "$looks" >&2
				executed "$bin" "$secs" "$names/$profile-$name-$look.txt"
				runs+=("$name:$names/$profile-$name-$look.txt:$bin")
			done
		done
	done
	lists write "${runs[@]}"
	[ -n "$keep" ] || rm -rf "$names"
	printf 'build again (cargo build --release) and the binary is linked with the new list\n' >&2
}

# ---------------------------------------------------------------------------
# check
# ---------------------------------------------------------------------------

cmd_check() {
	local idle=30 name=configured bins=()
	while [ $# -gt 0 ]; do
		case "$1" in
		--idle)
			idle="${2:?--idle takes seconds}"
			shift 2
			;;
		--first-run | --plugins | --mcp)
			name="${1#--}"
			shift
			;;
		-*) die "check: unknown argument '$1'" ;;
		*)
			bins+=("$1")
			shift
			;;
		esac
	done
	need tmux python3 nm valgrind callgrind_control
	[ ${#bins[@]} -gt 0 ] || die "check: name a binary"
	local bin stale=0
	for bin in "${bins[@]}"; do
		[ -x "$bin" ] || die "$bin: not an executable"
		bin="$(readlink -f "$bin")"
		scenario "$name" "$bin"
		executed "$bin" "$idle" "$WORK/ran"
		lists check "$name:$WORK/ran:$bin" || stale=1
	done
	return "$stale"
}

# ---------------------------------------------------------------------------
# section
# ---------------------------------------------------------------------------

# section_sizes BINARY — "IDLE_BYTES TEXT_BYTES" (0 for a missing section).
section_sizes() {
	readelf -SW "$1" | python3 -I -c '
import sys
want = {sys.argv[1]: 0, ".text": 0}
for line in sys.stdin:
    cells = line.replace("[", " ").replace("]", " ").split()
    if len(cells) > 5 and cells[1] in want and cells[2] == "PROGBITS":
        want[cells[1]] = int(cells[5], 16)
print(want[sys.argv[1]], want[".text"])
' "$SECTION"
}

cmd_section() {
	need readelf python3
	[ $# -gt 0 ] || die "section: name a binary"
	local bin idle text
	for bin in "$@"; do
		[ -f "$bin" ] || die "$bin: no such file"
		read -r idle text < <(section_sizes "$bin")
		if [ "$idle" = 0 ]; then
			printf '%s: no %s section — not laid out (%d kB of code)\n' "$bin" "$SECTION" "$((text / 1024))"
		else
			printf '%s: %s %d kB, the rest of the code %d kB\n' "$bin" "$SECTION" "$((idle / 1024))" "$((text / 1024))"
		fi
	done
}

# ---------------------------------------------------------------------------
# measure
# ---------------------------------------------------------------------------

status_field() { awk -v key="$2:" '$1 == key { print $2 }' "/proc/$1/status"; }
median() { printf '%s\n' "$@" | sort -n | awk '{ row[NR] = $1 } END { print row[int((NR + 1) / 2)] }'; }

# The resident part of the binary's own executable mapping, in kB.
text_rss() {
	awk -v bin="$2" '
		/^[0-9a-f]+-[0-9a-f]+ / { mine = ($6 == bin && $2 ~ /x/) }
		/^Rss:/ && mine { total += $2 }
		END { print total + 0 }' "/proc/$1/smaps"
}

# The part of that which is not in the idle section, in kB, or `?` where the
# kernel won't say which pages are there: what it costs that something ran
# which the list doesn't have.
stray_rss() {
	python3 -I - "$1" "$2" "$SECTION" <<'PY' 2>/dev/null || printf '?\n'
import struct
import subprocess
import sys

pid, binary, section = sys.argv[1:]
PAGE = 4096
table = subprocess.run(["readelf", "-SW", binary], capture_output=True, text=True, check=True)
first = last = 0
for line in table.stdout.splitlines():
    cells = line.replace("[", " ").replace("]", " ").split()
    if len(cells) > 5 and cells[1] == section:
        first = int(cells[4], 16)
        last = first + int(cells[5], 16)
stray = 0
with open(f"/proc/{pid}/pagemap", "rb") as pages:
    for line in open(f"/proc/{pid}/maps"):
        span, access, offset, _, _, *path = line.split(None, 5)
        if "x" not in access or path != [binary + "\n"]:
            continue
        start, end = (int(at, 16) for at in span.split("-"))
        pages.seek(start // PAGE * 8)
        entries = struct.iter_unpack("<Q", pages.read((end - start) // PAGE * 8))
        for index, (entry,) in enumerate(entries):
            at = int(offset, 16) + index * PAGE
            stray += entry >> 63 and not first <= at < last
print(stray * PAGE // 1024)
PY
}

# idle_once BINARY SETTLE — "VmRSS RssAnon RssFile TEXT STRAY" of one launch, kB.
idle_once() {
	local bin="$1" settle="$2" pid row
	launch "$bin"
	wait_screen "Alter Zero" 60
	sleep "$settle"
	pid="$(app_pid "$bin")" || die "the session is gone"
	row="$(status_field "$pid" VmRSS) $(status_field "$pid" RssAnon) $(status_field "$pid" RssFile)"
	row+=" $(text_rss "$pid" "$bin") $(stray_rss "$pid" "$bin")"
	"$PROOF"
	stop
	printf '%s\n' "$row"
}

# measure_state LABEL BINARY RUNS SETTLE — the median launch.
measure_state() {
	local label="$1" bin="$2" runs="$3" settle="$4"
	local rss=() anon=() file=() text=() stray=() r a f t s i
	for i in $(seq 1 "$runs"); do
		read -r r a f t s < <(idle_once "$bin" "$settle")
		rss+=("$r")
		anon+=("$a")
		file+=("$f")
		text+=("$t")
		stray+=("$s")
	done
	r="$(median "${rss[@]}")"
	printf '  %-14s %6d kB (%5.2f MB)   anonymous %5d kB   file-backed %6d kB   its code %5d kB, %s kB of it outside %s\n' \
		"$label" "$r" "$(echo "$r / 1024" | bc -l)" "$(median "${anon[@]}")" "$(median "${file[@]}")" \
		"$(median "${text[@]}")" "$(median "${stray[@]}")" "$SECTION"
}

cmd_measure() {
	local runs=5 settle=8 name=configured config="" bins=()
	EXTRA_ENV=()
	while [ $# -gt 0 ]; do
		case "$1" in
		--runs)
			runs="${2:?--runs takes a count}"
			shift 2
			;;
		--settle)
			settle="${2:?--settle takes seconds}"
			shift 2
			;;
		--first-run | --plugins | --mcp)
			name="${1#--}"
			shift
			;;
		--config-home)
			config="${2:?--config-home takes a directory}"
			[ -d "$config" ] || die "$config: no such directory"
			shift 2
			;;
		--env)
			EXTRA_ENV+=("${2:?--env takes KEY=VALUE}")
			shift 2
			;;
		-*) die "measure: unknown argument '$1'" ;;
		*)
			bins+=("$1")
			shift
			;;
		esac
	done
	need tmux python3 readelf bc
	[ ${#bins[@]} -gt 0 ] || die "measure: name a binary"
	local given bin copy idle text label
	for given in "${bins[@]}"; do
		[ -x "$given" ] || die "$given: not an executable"
		# The fixture is made by the binary as given; what is measured is a
		# copy of its own — a file nothing else has open, sitting in the page
		# cache exactly as this script put it there.
		given="$(readlink -f "$given")"
		if [ -n "$config" ]; then
			fixture "$given"
			cp -a "$config"/. "$WORK/cfg"/
			scenario_first_run "$given"
			label="the config home $config"
		else
			scenario "$name" "$given"
			label="$(printf '%s' "$name" | tr - ' ')"
		fi
		copy="$WORK/bin/alter-zero"
		cp "$given" "$copy"
		bin="$(readlink -f "$copy")"
		read -r idle text < <(section_sizes "$bin")
		printf '%s — %s, %s %d kB of %d kB of code\n' "$given" "$label" "$SECTION" "$((idle / 1024))" "$(((idle + text) / 1024))"
		# How much of a file is resident depends on how it reached the page
		# cache: the kernel maps the whole block a fault lands in, and a file
		# read from disk sits in larger blocks than one just written. Both
		# are states a user's binary is in — just installed, or after a
		# reboot — so both are measured.
		measure_state "just written" "$bin" "$runs" "$settle"
		sync "$bin"
		dd if="$bin" iflag=nocache count=0 status=none
		cat "$bin" >/dev/null
		measure_state "read from disk" "$bin" "$runs" "$settle"
	done
}

case "${1:-}" in
profile)
	shift
	cmd_profile "$@"
	;;
check)
	shift
	cmd_check "$@"
	;;
measure)
	shift
	cmd_measure "$@"
	;;
section)
	shift
	cmd_section "$@"
	;;
*)
	# The header comment, as the usage.
	awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "${BASH_SOURCE[0]}"
	exit 2
	;;
esac
