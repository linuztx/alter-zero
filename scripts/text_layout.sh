#!/usr/bin/env bash
# scripts/text_layout.sh — the idle text layout's tooling (docs/performance/text-layout.md).
#
#   scripts/text_layout.sh profile [--idle SECS] [--no-build] [--names DIR]
#       Rewrite layout/idle-functions.txt (idle-functions-legacy.txt for
#       legacy symbols) from what sessions at rest have run:
#       build the release and the dist binary, run each under
#       valgrind's callgrind in every scenario below, and list what each
#       executed, one group a scenario. Build again afterwards and the
#       linker gathers the new list. --names keeps the raw lists of
#       executed symbols in DIR.
#   scripts/text_layout.sh check [--idle SECS] [--windows N] [--SCENARIO]... BINARY...
#       Whether the lists have gone stale: name what a session of each
#       binary runs that they don't have, in every scenario or the ones
#       given. Each keeps the 64 kB of code around it in memory. More than
#       N (8) of those windows in a scenario fail it: take the profile again.
#   scripts/text_layout.sh measure [--runs N] [--settle SECS] [--SCENARIO |
#                                  --config-home DIR [--env KEY=VALUE]...] BINARY...
#       Each binary's resident memory at rest, freshly written and read
#       back from disk, beside its idle section, and how much of its code
#       is resident outside that section.
#       A configured session unless another scenario is named; --config-home
#       starts from a copy of DIR instead (--env adds to the environment).
#   scripts/text_layout.sh section BINARY...
#       The idle section's size beside the rest of the code.
#
# The scenarios, each a config home the binary under test makes for itself by
# being driven through a short session, so hardly a file here is in a format
# this script has to know:
#
#   --configured   the state nearly every session starts in: a provider
#                  signed in to and a model that thinks chosen, a turn taken,
#                  a theme, a setting and a permission mode changed, in a git
#                  checkout with an AGENTS.md
#   --first-run    an empty config home, the offline demo backend
#   --plugins      the configured session with a plugin on that brings a
#                  skill, a command, an agent and a hook
#   --daily        the configured session as the first of a day, which sends
#                  the telemetry ping, checks for an update and finds one, and
#                  hears something new from the Alter Zero team
#   --mcp          the configured session with four MCP servers connected:
#                  one it starts, and three over HTTPS, signed in to, open to
#                  anyone and with a key
#   --resumed      the configured session going on with a saved conversation,
#                  the one of the two turns below
#   --turns        the configured session after two turns: the agent has
#                  thought, read, written, edited and run something and
#                  answered in markdown, `/` was opened and closed, and the
#                  next message was answered. The conversation has a title,
#                  and the message after that is suggested
#   --anthropic    the same two turns with a provider that is spoken to in
#                  Anthropic's format instead of Chat Completions
#   --responses    the same in OpenAI's Responses
#   --tools        the session after two turns, once the agent has used what
#                  else it has: a checklist, a skill, another agent, calls
#                  side by side, a question, a command left running
#   --mcp-tools    the session with the four servers after two turns, once
#                  the agent has looked two of their tools up and used them
#   --everyday     the session after two turns, once its user has done what
#                  users do: resized the terminal, opened the transcript and
#                  the model picker, run a command, changed the permission
#                  mode, allowed a command and stopped it, taken a message
#                  back, sent one during a turn that names a file, and left
#                  until the recap came
#
# Nothing leaves the machine. Every launch is in a private tmux server, in an
# environment holding nothing but PATH, TERM and what is set below. A stub on
# the loopback is the provider, the telemetry collector, the release page and
# the MCP servers, and speaks HTTPS as they all do. What the first launch does
# once a day (the ping, the update check, the look for announcements) lands
# there, so the launches that are looked at find it done, as a session that is
# not the day's first does.
#
# What a fixture leaves out is what a list then lacks, and no check says so:
# keep it like what people have.
#
# Needs tmux, python3, git, openssl and binutils (nm, readelf); `profile` and
# `check` need valgrind.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LIST="$ROOT/layout/idle-functions.txt"
SECTION=".text.idle"
PARTS="$ROOT/scripts/text_layout"
SCENARIOS=(configured first-run plugins daily mcp resumed turns anthropic responses tools mcp-tools everyday)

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
# Where the sessions are started, in WORK.
PROJECT=""
SOCK="az-layout-$$"
# What stands in for the network: its process and its address.
STUB_PID=""
STUB=""
# Variables `measure --env` adds to every launch.
EXTRA_ENV=()
# The sessions being looked at side by side.
BESIDE=()
cleanup() {
	# Stopped twice, it still finishes.
	trap '' INT TERM
	[ ${#BESIDE[@]} = 0 ] || kill "${BESIDE[@]}" 2>/dev/null || true
	tmux -L "$SOCK" kill-server 2>/dev/null || true
	# tmux leaves a dead server's socket behind.
	rm -f "${TMUX_TMPDIR:-/tmp}/tmux-$(id -u)/$SOCK"
	[ -z "$STUB_PID" ] || kill "$STUB_PID" 2>/dev/null || true
	[ -z "$WORK" ] || rm -rf "$WORK"
}
trap cleanup EXIT

# ---------------------------------------------------------------------------
# The fixture: a home, a config home, a project, a stub on the loopback.
# ---------------------------------------------------------------------------

# The stub's certificates: its own, the authority's that signed it and the
# root's that signed that one, each with a key of another kind, as in the
# chains real servers send. The sessions trust the root.
certificates() {
	local dir="$1"
	mkdir -p "$dir"
	openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=layout root" \
		-keyout "$dir/root.key" -out "$dir/root.pem"
	certificate "$dir" authority P-384 root "basicConstraints=critical,CA:TRUE"
	certificate "$dir" server P-256 authority "subjectAltName=DNS:localhost,IP:127.0.0.1"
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

# One process for everything a session reaches over the network.
start_stub() {
	local i
	certificates "$WORK/tls" 2>"$WORK/tls.log" || die "no certificates: $(tail -3 "$WORK/tls.log")"
	printf '0.02\n' >"$WORK/pace"
	python3 -I "$PARTS/stub.py" "$WORK" "$PROJECT" &
	STUB_PID=$!
	for i in $(seq 1 100); do
		if [ -s "$WORK/port" ]; then
			STUB="https://localhost:$(cat "$WORK/port")"
			return 0
		fi
		sleep 0.1
	done
	die "the stub did not start"
}

# A fresh fixture for BINARY: an empty home and config home, a project that
# is a git checkout with an AGENTS.md, and the stub, whose release page has
# nothing newer and whose collector has a question out.
fixture() {
	local bin="$1" version
	tmux -L "$SOCK" kill-server 2>/dev/null || true
	[ -z "$STUB_PID" ] || kill "$STUB_PID" 2>/dev/null || true
	STUB_PID=""
	[ -z "$WORK" ] || rm -rf "$WORK"
	WORK="$(mktemp -d)"
	PROJECT="$WORK/home/src/a-project-with-a-name-of-some-length"
	mkdir -p "$WORK/cfg" "$WORK/bin" "$PROJECT"
	printf '# Project\n\nA small project. Keep changes small and run the tests.\n' >"$PROJECT/AGENTS.md"
	run_plain git init -q -b feat/a-branch-of-some-length
	run_plain git add .
	run_plain git -c user.name=layout -c user.email=layout@localhost -c commit.gpgsign=false \
		commit -q -m "A project"
	version="$("$bin" --version 2>/dev/null | awk '{ print $NF }')"
	printf '%s\n' "${version:-0.0.0}" >"$WORK/release"
	printf '1\n' >"$WORK/news"
	start_stub
}

# The sanitized environment, as `env -i` words. The collector goes by its
# address: a host's name that is not of letters alone, as the real one's isn't,
# takes other code to read.
session_env() {
	printf '%s\n' \
		"PATH=$PATH" "TERM=xterm-256color" "LANG=C.UTF-8" "HOME=$WORK/home" \
		"ALTER_ZERO_CONFIG_DIR=$WORK/cfg" "ALTER_ZERO_SESSIONS_DIR=$WORK/sessions" \
		"ALTER_ZERO_TELEMETRY_URL=${STUB/localhost/127.0.0.1}/ping" "ALTER_ZERO_UPDATE_URL=$STUB" \
		"ALTER_ZERO_CA_FILE=$WORK/tls/root.pem" \
		"NO_PROXY=localhost,127.0.0.1" "no_proxy=localhost,127.0.0.1" \
		"${EXTRA_ENV[@]}"
}

# launch COMMAND... — the command in a new pane of the private server, of SIZE
# columns and rows, in the project directory and the sanitized environment.
SIZE="120 40"
launch() {
	local cmd="exec env -i" word pane
	pane=(-x "${SIZE% *}" -y "${SIZE#* }" -c "$PROJECT")
	while IFS= read -r word; do
		[ -z "$word" ] || cmd+=" $(printf '%q' "$word")"
	done < <(session_env)
	for word in "$@"; do
		cmd+=" $(printf '%q' "$word")"
	done
	tmux -f /dev/null -L "$SOCK" new-session -d "${pane[@]}" "$cmd" 2>/dev/null ||
		{
			sleep 1
			tmux -f /dev/null -L "$SOCK" new-session -d "${pane[@]}" "$cmd"
		}
}
# Run COMMAND... to its end in the same environment, outside tmux.
run_plain() {
	local words=() word
	while IFS= read -r word; do
		[ -z "$word" ] || words+=("$word")
	done < <(session_env)
	(cd "$PROJECT" && env -i "${words[@]}" "$@")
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
# home, shows the telemetry notice and makes the day's ping and its checks.
# The team's question is left where it stands, over the input box.
scenario_first_run() {
	launch "$1"
	wait_screen "Alter Zero" 60
	sleep 3
	quit_session
}

# say_hello N — the shortest turn, a word and one back: the session's Nth.
say_hello() {
	type_text "hello"
	press Enter
	wait_screen "Stub reply $1" 60
}
# What closes a turn, behind its `✻`, or bare in a build from before the mark.
TURN_OVER="^(✻ )?[A-Z][a-z]+ for ([0-9]+m )?[0-9]+s"
# scenario_configured BINARY [FORMAT] — a configured session: a provider with
# a key, spoken to in FORMAT, a model chosen from its listing, a turn taken, a
# theme, a setting and a permission mode changed, and the team's question
# skipped.
scenario_configured() {
	local bin="$1" format="${2:-chat}"
	cat >"$WORK/cfg/providers.toml" <<TOML
[providers.layout]
name = "Layout"
api_key_env = "LAYOUT_API_KEY"
wire_api = "$format"

[providers.layout.kwargs]
api_base = "$STUB/v1"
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
	# bare in a build from before the mark, then how far it thinks, its
	# provider in a build that names it, and the gap before the gauge, the
	# row's end, or the ` · ` of the one-row footer before that. Any of those
	# builds can then be measured as a baseline.
	wait_screen "^  (◆ )?layout-model( [a-z]+)?( \\(layout\\))?( {2,}| ·|$)" 30
	say_hello 1
	wait_screen "$TURN_OVER" 60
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
	# A build from before announcements keeps no such file.
	if [ -e "$WORK/cfg/announcements.json" ]; then
		wait_screen "/announcements to answer" 20
		type_text "/announcements"
		press Enter
		wait_screen "Esc to skip" 20
		press Escape
	fi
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

# With MCP servers: the configured session, plus one server it starts and
# three it reaches over HTTPS: one the user has signed in to, whose token has
# run out since, one open to anyone, and one with a key in its config. Between
# them they have more tools than a request takes along, so the session keeps
# the catalog it searches, and one prompt and one resource each.
scenario_mcp() {
	local bin="$1"
	scenario_configured "$bin"
	run_plain "$bin" mcp add local -e LOG_LEVEL=info -- python3 -I "$PARTS/stub.py" stdio >/dev/null ||
		die "this binary has no mcp commands (measure it without --mcp)"
	run_plain "$bin" mcp add remote --url "$STUB/mcp" >/dev/null
	cat >"$WORK/cfg/mcp-auth.json" <<JSON
{"servers": {"$STUB/mcp": {"access_token": "old", "refresh_token": "layout",
  "expires_at": 1, "client_id": "layout", "token_endpoint": "$STUB/token"}}}
JSON
	run_plain "$bin" mcp add older --url "$STUB/older" >/dev/null
	run_plain "$bin" mcp add keyed --url "$STUB/keyed" -H "Authorization: Bearer layout" >/dev/null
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

# The launch that follows is its day's first: the last ping, the last checks
# and the last word of an update are dated back. There is an update, and the
# team has said something new.
LONG_AGO=2000-01-01
DATED=(telemetry.json update.json announcements.json)
another_day() {
	printf '99.0.0\n' >"$WORK/release"
	printf '2\n' >"$WORK/news"
	python3 -I - "$LONG_AGO" "${DATED[@]/#/$WORK/cfg/}" <<'PY'
import json
import os
import sys

long_ago, *paths = sys.argv[1:]
for path in paths:
    if not os.path.exists(path):  # from a build that keeps none
        continue
    with open(path) as file:
        saved = json.load(file)
    # By their names, so a file that spells them another way stops the script.
    days = saved.keys() & {"last_ping_day", "last_check_day", "notice_day"}
    if not days:
        sys.exit(f"{path} says nothing of a day")
    saved.update(dict.fromkeys(days, long_ago))
    with open(path, "w") as file:
        json.dump(saved, file)
PY
}

# With a conversation to go on with: the configured session, and one after it
# that took two turns.
scenario_resumed() {
	local bin="$1"
	scenario_configured "$bin"
	session turns "$bin"
	sleep 1
	quit_session
}

# takes_turns SCENARIO — whether that is a session in use.
takes_turns() {
	case "$1" in
	turns | anthropic | responses | tools | mcp-tools | everyday) ;;
	*) return 1 ;;
	esac
}
# Two turns, once the session is up: a request the stub's model works on
# (`jobs`) and answers, then `/` opened and closed, as the next message
# starts for many, and that message, which carries the first turn along.
take_turns() {
	rm -f "$PROJECT/hello.py" "$PROJECT/go"
	type_text "some work"
	wait_screen "❯ some work" 120
	press Enter
	wait_screen "Stub work done" 600
	wait_screen "$TURN_OVER" 300
	type_text "/"
	wait_screen "/(clear|compact|archive|cd) " 120
	press Escape
	press BSpace
	say_hello 1
}
# Another, in which the agent uses its other tools. It asks something, and it
# leaves a command running: that ends once the turn is over, and is told of.
use_tools() {
	type_text "all your tools"
	press Enter
	wait_screen "Which greeting" 600
	press Enter
	wait_screen "1 shell still running" 600
	touch "$PROJECT/go"
	wait_screen 'Background command "A server" completed' 300
}
# Another, in which it uses two of the servers' tools.
ask_servers() {
	type_text "ask a server"
	press Enter
	wait_screen "Called Local" 600
}
# What the user does beside sending messages, and then nobody there for as long
# as it takes to be recapped. A page and the transcript take the place of the
# footer, where the project is named: with that back, they are closed.
RECAP_AFTER=15
use_app() {
	local pace
	tmux -L "$SOCK" resize-window -x 100 -y 30
	press C-o
	wait_screen "T R A N S C R I P T" 120
	press C-o
	wait_screen "a-project-with-a-name" 120
	type_text "/model"
	press Enter
	wait_screen "Select model" 120
	press Escape
	wait_screen "a-project-with-a-name" 120
	type_text '!echo $((40 + 2))'
	press Enter
	wait_screen "⎿  42" 120
	# A message the model has said nothing to yet is given back.
	pace="$(cat "$WORK/pace")"
	printf '600\n' >"$WORK/pace"
	type_text "never"
	press Enter
	wait_screen "esc to interrupt" 120
	press Escape
	type_text " mind"
	wait_screen "^❯ never mind" 120
	press C-u
	printf '%s\n' "$pace" >"$WORK/pace"
	# A command that is asked about, allowed and stopped.
	press BTab
	press BTab
	wait_screen "⏵⏵ manual" 120
	type_text "a long job"
	press Enter
	wait_screen "1\. Yes" 300
	press Enter
	wait_screen "Running…" 300
	press Escape
	wait_screen "Conversation interrupted" 120
	press BTab
	press BTab
	wait_screen "⏵⏵ auto" 120
	# A message sent while the next one runs.
	type_text "a long job"
	press Enter
	wait_screen "Running…" 300
	type_text "what does @hel"
	wait_screen "→ hello.py" 120
	press Tab
	type_text "do?"
	press Enter
	wait_screen "^❯$" 120
	touch "$PROJECT/go"
	wait_screen "Stub reply 2" 300
	# What a terminal says once its window is left, and entered again.
	press -H 1b 5b 4f
	wait_screen "● Recap" 120
	press -H 1b 5b 49
}

# scenario NAME BINARY — a fresh fixture left as that scenario's sessions find it.
scenario() {
	local name="$1" bin="$2"
	fixture "$bin"
	case "$name" in
	configured | daily | turns | tools | everyday) scenario_configured "$bin" ;;
	anthropic | responses) scenario_configured "$bin" "$name" ;;
	first-run) scenario_first_run "$bin" ;;
	plugins) scenario_plugins "$bin" ;;
	mcp | mcp-tools) scenario_mcp "$bin" ;;
	resumed) scenario_resumed "$bin" ;;
	*) die "no scenario named $name" ;;
	esac
}

# session NAME COMMAND... — launch the command as that scenario's sessions
# are, and take it to where it comes to rest.
session() {
	local name="$1" up="Alter Zero"
	shift
	case "$name" in
	# In another terminal than the others: one that says which it is, where
	# theirs is asked, and too small for the names in the footer.
	first-run)
		local SIZE="80 24"
		set -- env TERM_PROGRAM=vscode "$@"
		;;
	daily) another_day ;;
	# What was said fills the screen, and the banner is above it.
	resumed)
		up="$TURN_OVER"
		set -- "$@" --continue
		;;
	everyday) set -- env ALTER_ZERO_AUTO_RECAP_SECS="$RECAP_AFTER" "$@" ;;
	esac
	# The mode a session is in until it is told otherwise, where a model
	# reviews a command: the fixture was left in another.
	! takes_turns "$name" || set -- env ALTER_ZERO_PERMISSION_MODE=auto "$@"
	launch "$@"
	wait_screen "$up" 300
	! takes_turns "$name" || take_turns
	case "$name" in
	tools) use_tools ;;
	mcp-tools) ask_servers ;;
	everyday) use_app ;;
	esac
}

# proven NAME — that the session was in the state its scenario is of: a list
# taken from one that was not would look like any other. Asked once it has been
# looked at, since the asking runs code of its own.
proven() {
	case "$1" in
	daily)
		# A day is noted for a ping that arrived, for the card that says there
		# is an update, and for news that was asked for.
		! grep -qs "$LONG_AGO" "${DATED[@]/#/$WORK/cfg/}" ||
			die "the session made no ping, found no update or asked for no news"
		[ ! -e "$WORK/cfg/announcements.json" ] || wait_screen "/announcements to read" 20
		;;
	mcp | mcp-tools) servers_connected ;;
	esac
}

# is_scenario NAME
is_scenario() {
	local name
	for name in "${SCENARIOS[@]}"; do
		[ "$name" != "$1" ] || return 0
	done
	return 1
}

# ---------------------------------------------------------------------------
# What a session has run, and the lists
# ---------------------------------------------------------------------------

# executed BINARY SCENARIO IDLE_SECS OUT — every function a session of BINARY
# at rest in SCENARIO has executed, by its raw symbol name, one a line. The
# fixture is the scenario's.
executed() {
	local bin="$1" name="$2" idle="$3" out="$4" pid
	# Callgrind makes a session some fifty times slower. The model has to slow
	# down with it, or all it says is there at once and nothing is drawn while
	# it is being said.
	printf '0.25\n' >"$WORK/pace"
	session "$name" valgrind --tool=callgrind --demangle=no --dump-instr=no --collect-jumps=no \
		"--callgrind-out-file=$WORK/callgrind.out" "$bin"
	sleep "$idle"
	! takes_turns "$name" || {
		# After a pause the next message has to open its connection again.
		case "$name" in turns | anthropic | responses) say_hello 2 ;; esac
		# A build from before these can be measured, but not profiled.
		wait_screen "❯ run the tests" 120
		wait_screen " Greet from hello.py ─" 120
		sleep 10
	}
	# The pane became valgrind, which is where the session runs. A search by
	# command line finds the tmux server first: it was told the same words.
	pid="$(tmux -L "$SOCK" list-panes -a -F '#{pane_pid}' | head -1)"
	# Asked in the session's environment: valgrind listens on a pipe with the
	# user in its name, which is who that environment says, and it says nobody.
	run_plain callgrind_control -d "$pid" >/dev/null 2>&1 || true
	# That dump is numbered, and closes with its totals. What the session runs
	# from here on goes to another, which nobody reads.
	grep -qs '^totals:' "$WORK/callgrind.out.1" || die "callgrind dumped nothing for $bin"
	proven "$name"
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
}
# look BINARY SCENARIO IDLE_SECS OUT — `executed`, from a fresh fixture.
look() {
	scenario "$2" "$1"
	executed "$@"
}

# beside TAG COMMAND... — the command in the background, with a fixture and a
# tmux server of its own. `together` waits for them all.
beside() {
	local tag="$1"
	shift
	(
		WORK="" STUB_PID="" SOCK="$SOCK-$tag" BESIDE=()
		trap cleanup EXIT
		"$@"
	) &
	BESIDE+=("$!")
}
together() {
	local pid failed=0
	for pid in "${BESIDE[@]}"; do
		wait "$pid" || failed=1
	done
	BESIDE=()
	[ "$failed" = 0 ] || die "a session did not come to rest where its scenario does"
}

# lists write RUN... | lists check WINDOWS RUN... — see lists.py. A RUN is
# SCENARIO:NAMES:BINARY.
lists() {
	python3 -I "$PARTS/lists.py" "$LIST" "$SECTION" "$@"
}

# ---------------------------------------------------------------------------
# profile
# ---------------------------------------------------------------------------

cmd_profile() {
	local idle=150 build=1 names=""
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
			names="${2:?--names takes a directory}"
			mkdir -p "$names"
			names="$(cd "$names" && pwd)"
			shift 2
			;;
		*) die "profile: unknown argument '$1'" ;;
		esac
	done
	need tmux python3 git openssl nm valgrind callgrind_control
	# Most providers have an address of each kind, and a connection to a host
	# that does is made another way.
	python3 -I -c 'import socket; socket.getaddrinfo("localhost", 0, socket.AF_INET6)' 2>/dev/null ||
		die "localhost has no IPv6 address here, as most hosts do: add '::1 localhost' to /etc/hosts"
	WORK="$(mktemp -d)"
	names="${names:-$WORK}"
	local target="${CARGO_TARGET_DIR:-$ROOT/target}"
	local profile bin name secs looks look out runs=()
	for profile in release dist; do
		bin="$target/$profile/alter-zero"
		if [ "$build" = 1 ]; then
			printf 'building the %s binary\n' "$profile" >&2
			(cd "$ROOT" && cargo build --profile "$profile" --bin alter-zero)
		fi
		[ -x "$bin" ] || die "$bin is not built (drop --no-build)"
		bin="$(readlink -f "$bin")"
		printf 'profiling the %s binary, idle for %ss\n' "$profile" "$idle" >&2
		for name in "${SCENARIOS[@]}"; do
			# Where threads work beside each other, some of what a session
			# runs hangs on which gets there first: that is looked at again.
			looks=1
			case "$name" in mcp | turns) looks=3 ;; esac
			for look in $(seq "$looks"); do
				# The first look is the long one: past the banner mascot's
				# nap. In the others the next message comes just past the
				# half a minute a connection is kept unused, and is what
				# finds it expired: in the first it has been closed by then.
				secs=30
				[ "$look" != 1 ] || secs="$idle"
				out="$names/$profile-$name-$look.txt"
				beside "$profile-$name-$look" look "$bin" "$name" "$secs" "$out"
				runs+=("$name:$out:$bin")
			done
		done
		# One build at a time: under valgrind a session takes a core.
		together
	done
	lists write "${runs[@]}"
	printf 'build again (cargo build --release) and the binary is linked with the new list\n' >&2
}

# ---------------------------------------------------------------------------
# check
# ---------------------------------------------------------------------------

cmd_check() {
	local idle=30 windows=8 names=() bins=() bin name out runs=()
	while [ $# -gt 0 ]; do
		case "$1" in
		--idle)
			idle="${2:?--idle takes seconds}"
			shift 2
			;;
		--windows)
			windows="${2:?--windows takes a count}"
			shift 2
			;;
		-*)
			is_scenario "${1#--}" || die "check: unknown argument '$1'"
			names+=("${1#--}")
			shift
			;;
		*)
			bins+=("$1")
			shift
			;;
		esac
	done
	need tmux python3 git openssl nm valgrind callgrind_control
	[ ${#bins[@]} -gt 0 ] || die "check: name a binary"
	[ ${#names[@]} -gt 0 ] || names=("${SCENARIOS[@]}")
	WORK="$(mktemp -d)"
	for bin in "${bins[@]}"; do
		[ -x "$bin" ] || die "$bin: not an executable"
		bin="$(readlink -f "$bin")"
		for name in "${names[@]}"; do
			out="$WORK/${#runs[@]}.txt"
			beside "$name" look "$bin" "$name" "$idle" "$out"
			runs+=("$name:$out:$bin")
		done
		together
	done
	lists check "$windows" "${runs[@]}"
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

# idle_once BINARY SCENARIO SETTLE — "VmRSS RssAnon RssFile TEXT STRAY" of one launch, kB.
idle_once() {
	local bin="$1" name="$2" settle="$3" pid row
	session "$name" "$bin"
	sleep "$settle"
	pid="$(app_pid "$bin")" || die "the session is gone"
	row="$(status_field "$pid" VmRSS) $(status_field "$pid" RssAnon) $(status_field "$pid" RssFile)"
	row+=" $(text_rss "$pid" "$bin") $(stray_rss "$pid" "$bin")"
	proven "$name"
	stop
	printf '%s\n' "$row"
}

# measure_state LABEL BINARY SCENARIO RUNS SETTLE — the median launch.
measure_state() {
	local label="$1" bin="$2" name="$3" runs="$4" settle="$5"
	local rss=() anon=() file=() text=() stray=() r a f t s i
	for i in $(seq 1 "$runs"); do
		read -r r a f t s < <(idle_once "$bin" "$name" "$settle")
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
		--config-home)
			config="${2:?--config-home takes a directory}"
			[ -d "$config" ] || die "$config: no such directory"
			shift 2
			;;
		--env)
			EXTRA_ENV+=("${2:?--env takes KEY=VALUE}")
			shift 2
			;;
		-*)
			is_scenario "${1#--}" || die "measure: unknown argument '$1'"
			name="${1#--}"
			shift
			;;
		*)
			bins+=("$1")
			shift
			;;
		esac
	done
	need tmux python3 git openssl readelf bc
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
		measure_state "just written" "$bin" "$name" "$runs" "$settle"
		sync "$bin"
		dd if="$bin" iflag=nocache count=0 status=none
		cat "$bin" >/dev/null
		measure_state "read from disk" "$bin" "$name" "$runs" "$settle"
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
