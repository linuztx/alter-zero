#!/usr/bin/env bash
# Phase 225 — announcements

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# announcements — what the author says or asks, over the empty box, and the
# answers people send back (docs/distribution/announcements.md). A Python stub
# stands in for the collector: it lists the announcements in a file, logs
# every request it gets and answers a POST with the status in another file.
# The launches below UNSET the suite-wide ALTER_ZERO_ANNOUNCEMENTS=0 and point
# the app at the stub. NO_PROXY keeps a developer's HTTP proxy off loopback.
S225="${S}_announce"
AN_TMP="$(mktemp -d "$SMOKE_TMP/announcements.XXXXXX")"
AN_LOG="$AN_TMP/requests.log"
AN_FEED="$AN_TMP/feed.json"
AN_STATUS="$AN_TMP/status"
AN_PORT_FILE="$AN_TMP/port"
AN_ASK="0123456789abcdef"
AN_SAY="fedcba9876543210"
AN_ASK_JSON="{\"id\":\"$AN_ASK\",\"kind\":\"yes_no\",\"title\":\"Would you use a plugin marketplace?\",\"body\":\"One place to browse and install.\",\"options\":[\"Yes\",\"No\"],\"reply\":true,\"ends\":\"2999-01-16\"}"
AN_SAY_JSON="{\"id\":\"$AN_SAY\",\"kind\":\"notice\",\"title\":\"Windows builds are out\",\"body\":\"Run the installer in PowerShell.\",\"options\":[],\"reply\":false,\"ends\":\"2999-01-16\"}"
printf '{"announcements":[%s]}' "$AN_ASK_JSON" >"$AN_FEED"
echo 503 >"$AN_STATUS"
touch "$AN_LOG"
python3 - "$AN_PORT_FILE" "$AN_LOG" "$AN_FEED" "$AN_STATUS" <<'PY' &
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer

port_file, log, feed, status = sys.argv[1:5]

class Stub(BaseHTTPRequestHandler):
    def note(self, body):
        with open(log, "a") as f:
            f.write(f"{self.command} {self.path} {self.headers.get('user-agent') or '-'} {body}\n")

    def do_GET(self):
        self.note("-")
        body = open(feed, "rb").read()
        self.send_response(200)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        self.note(self.rfile.read(int(self.headers.get("content-length") or 0)).decode())
        self.send_response(int(open(status).read()))
        self.send_header("content-length", "0")
        self.end_headers()

    def log_message(self, *_args):
        pass

server = HTTPServer(("127.0.0.1", 0), Stub)
with open(port_file, "w") as f:
    f.write(str(server.server_address[1]))
server.serve_forever()
PY
smoke_on_exit kill "$!"
poll 5 test -s "$AN_PORT_FILE" || fail "the stub collector never came up"
AN_VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
AN_BASE="env -u ALTER_ZERO_ANNOUNCEMENTS ${CFG_ENV_NOHIST/ALTER_ZERO_ANNOUNCEMENTS=0 /} ALTER_ZERO_ANNOUNCEMENTS_URL=http://127.0.0.1:$(cat "$AN_PORT_FILE") NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS"
AN_APP="$AN_BASE ALTER_ZERO_CONFIG_DIR=$AN_TMP/home $BIN"
AN_FILE="$AN_TMP/home/announcements.json"
AN_LINE="● Would you use a plugin marketplace?"
an_posts() { grep -c '^POST /v1/answers ' "$AN_LOG"; }
an_gets() { grep -c '^GET /v1/announcements ' "$AN_LOG"; }
an_posted() { [ "$(an_posts)" -ge "$1" ]; }
an_quit() {
	submit "$S225" "/quit"
	wait_gone 5 "$S225" || tmux kill-session -t "$S225" 2>/dev/null
}

# (a) The first launch: one request that names the app and nothing else, and
# the question over the empty box with the keys that act on it. Telemetry is
# off for this launch (the suite's own setting), and they show all the same.
launch "$S225" 90 30 "$AN_APP"
an_first="$(wait_pane 8 "$S225" -F "$AN_LINE")"
dump "the line over the box" "$an_first"
expect_has "$an_first" -F "$AN_LINE" "the question is not over the box"
expect_has "$an_first" -F "⎿  A question from the author · Enter to answer · Esc to hide" \
	"the line does not say what its keys do"
expect_eq "$(head -1 "$AN_LOG")" "GET /v1/announcements alter-zero/$AN_VERSION -" \
	"the request carries more than the app's version"

# (b) With a draft in the box the keys are the draft's.
type_text "$S225" "fix it"
an_draft="$(wait_pane 3 "$S225" -F "/announcements to answer")"
expect_has "$an_draft" -F "A question from the author · /announcements to answer" \
	"over a draft the line still offers Enter and Esc"
keys "$S225" C-u

# (c) Enter opens the page with nothing picked: a second Enter sends nothing.
wait_for 3 "$S225" -F "Enter to answer" || fail "the line's keys did not come back"
keys "$S225" Enter
an_page="$(wait_pane 3 "$S225" -F "y/n answer")"
dump "the page" "$an_page"
expect_has "$an_page" -F "From the author of Alter Zero · open until Jan 16" "the page does not say who asks"
expect_has "$an_page" -F "Sent with your app version, system and country" "the page does not say what goes with an answer"
expect_lacks "$an_page" -F "✓" "the page opened on an answer nobody picked"
keys "$S225" Enter
wait_for 3 "$S225" -F "Pick an answer first" || fail "an empty answer was not refused"
expect_eq "$(an_posts)" "0" "an answer nobody picked was sent"

# (d) y, a note, Enter: refused by the collector it stays on the page with the
# reason, and the next Enter sends it again under the same id.
keys "$S225" y
wait_for 3 "$S225" -F "❯ 1. Yes ✓" || fail "y did not pick Yes"
keys "$S225" Tab
wait_for 3 "$S225" -F "tab choices" || fail "Tab did not turn to the note"
type_text "$S225" "only if it's fast"
wait_for 3 "$S225" -F "❯ only if it's fast" || fail "the note is not on the page"
keys "$S225" Enter
an_refused="$(wait_pane 8 "$S225" -F "Couldn't send it")"
dump "an answer the collector refused" "$an_refused"
expect_has "$an_refused" -F "❯ only if it's fast" "a refused answer lost what was written"
echo 204 >"$AN_STATUS"
keys "$S225" Enter
an_sent="$(wait_pane 8 "$S225" -F "Answer sent — thank you")"
dump "the answer went" "$an_sent"
expect_has "$an_sent" -F "Answer sent — thank you" "the answer's toast did not show"
expect_lacks "$an_sent" -F "$AN_LINE" "the question is still over the box once answered"
poll 3 an_posted 2 || fail "the second Enter sent nothing"
expect_eq "$(an_posts)" "2" "the answer was not sent exactly once more"
if ! python3 - "$AN_LOG" "$AN_ASK" "$AN_VERSION" <<'PY'; then
import json, re, sys
posts = [line.split(" ", 3)[3] for line in open(sys.argv[1]) if line.startswith("POST ")]
first, second = (json.loads(body) for body in posts)
assert first == second, (first, second)
required = {"v", "announcement", "id", "picks", "text", "version", "os", "arch", "distro"}
assert required <= set(second) <= required | {"os_version"}, second
assert second["announcement"] == sys.argv[2] and second["version"] == sys.argv[3], second
assert second["picks"] == [0] and second["text"] == "only if it's fast", second
assert re.fullmatch(r"[0-9a-f]{32}", second["id"]), second
PY
	fail "the answer is not the promised shape, or a resend is not the same answer"
fi
expect_file_has "$AN_FILE" -F '"answered": true' "the answer was not recorded"

# (e) /announcements opens it again to change the answer, and says so.
submit "$S225" "/announcements"
wait_for 3 "$S225" -F "You answered this" || fail "/announcements did not open the answered question"
keys "$S225" Escape
an_quit

# (f) The relaunch: answered is answered, and one request a day is one.
launch "$S225" 90 30 "$AN_APP"
submit "$S225" "$USER_MSG"
wait_for 15 "$S225" -S -60 -- -F "$SETTLED_REPLY" || fail "the turn never settled"
an_again="$(pane "$S225" -S -60)"
expect_lacks "$an_again" -F "$AN_LINE" "an answered question came back"
expect_eq "$(an_gets)" "1" "the relaunch asked again on the same day"
an_quit

# (g) Another config home, a piece of news and a question: the line says the
# newest, Esc puts it away and the next takes its place; the list has both.
printf '{"announcements":[%s,%s]}' "$AN_SAY_JSON" "$AN_ASK_JSON" >"$AN_FEED"
launch "$S225" 90 30 "$AN_BASE ALTER_ZERO_CONFIG_DIR=$AN_TMP/two $BIN"
wait_for 8 "$S225" -F "● Windows builds are out" || fail "the newest is not the line"
pane_has "$S225" -F "News from the author · Enter to read · Esc to hide" || fail "news is offered as a question"
keys "$S225" Escape
an_hidden="$(wait_pane 3 "$S225" -F "$AN_LINE")"
dump "the next one, once the first is put away" "$an_hidden"
expect_has "$an_hidden" -F "Announcement hidden — /announcements shows it again" "Esc did not say where it went"
expect_lacks "$an_hidden" -F "● Windows builds are out" "Esc did not put the line away"
submit "$S225" "/announcements"
an_list="$(wait_pane 3 "$S225" -F "enter open")"
dump "the list" "$an_list"
expect_has "$an_list" -F "1. Windows builds are out · read" "the list does not say what was read"
expect_has "$an_list" -F "2. Would you use a plugin marketplace?" "the list lost the question"
keys "$S225" Escape
# A turn started past the line takes it away: it does not come back in the
# pause after every reply.
wait_for 3 "$S225" -F "Enter to answer" || fail "closing the list lost the line"
submit "$S225" "$USER_MSG"
wait_for 15 "$S225" -S -60 -- -F "$SETTLED_REPLY" || fail "the turn never settled"
an_past="$(wait_settled 10 "$S225" -E "$SUMMARY_RE")" || fail "the turn never ended"
dump "after a turn" "$an_past"
expect_lacks "$an_past" -F "$AN_LINE" "the line came back after a turn"
an_quit

# (h) The switch: ALTER_ZERO_ANNOUNCEMENTS=0 asks for nothing and makes the
# /settings row unavailable for the run.
an_before="$(an_gets)"
launch "$S225" 90 30 "$AN_BASE ALTER_ZERO_ANNOUNCEMENTS=0 ALTER_ZERO_CONFIG_DIR=$AN_TMP/off $BIN"
submit "$S225" "/announcements"
wait_for 3 "$S225" -F "Announcements are off — turn them on in /settings" || fail "/announcements does not say they are off"
submit "$S225" "/settings"
wait_for 3 "$S225" -F "Search by name or description" || fail "/settings did not open"
type_text "$S225" "announ"
an_row="$(wait_pane 3 "$S225" -E "Announcements +– unavailable")"
dump "the row under ALTER_ZERO_ANNOUNCEMENTS=0" "$an_row"
expect_has "$an_row" -E "Announcements +– unavailable" "the row can be turned on against the environment"
keys "$S225" Escape
keys "$S225" Escape
an_quit
expect_eq "$(an_gets)" "$an_before" "a request went out with announcements off"
[ ! -e "$AN_TMP/off/announcements.json" ] || fail "ALTER_ZERO_ANNOUNCEMENTS=0 still wrote announcements.json"
