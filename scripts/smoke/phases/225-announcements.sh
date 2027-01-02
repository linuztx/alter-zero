#!/usr/bin/env bash
# Phase 225 — announcements, and the answers to them

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# announcements (docs/distribution/announcements.md). What the maintainer has
# to say stands on one line over an idle, empty input box, and /announcements
# opens it: a poll, a yes or no, a question for words, a note.
#
# A Python stub stands in for the collector. It serves the feed it finds in
# one file, answers an answer with the status in another, and logs every
# request on a line of its own. The suite pins telemetry off, which keeps the
# app from asking at all, so these launches turn it on, each in a config home
# of its own: what was answered is the user's, not the directory's.
S225="${S}_announcements"
AN="$(mktemp -d "$SMOKE_TMP/announcements.XXXXXX")"
AN_LOG="$AN/requests.log"
AN_FEED="$AN/feed.json"
AN_STATUS="$AN/status"
AN_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
: >"$AN_LOG"
echo 204 >"$AN_STATUS"
cat >"$AN_FEED" <<'JSON'
{"v":1,"announcements":[
{"id":"poll00000001","kind":"poll","title":"What should we build next?","body":"Pick what you would use every day.","options":["Voice input","Vim keys","Shared sessions"],"other":true},
{"id":"yesno0000001","kind":"yes_no","title":"Do you work over SSH?","options":["Yes","No"],"comment":true},
{"id":"text00000001","kind":"text","title":"What slows you down?"}
]}
JSON
python3 - "$AN_PORT" "$AN" <<'PY' &
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer

port, home = int(sys.argv[1]), sys.argv[2]

def read(name):
    with open(f"{home}/{name}") as f:
        return f.read()

class Stub(BaseHTTPRequestHandler):
    def log(self, body=""):
        agent = self.headers.get("user-agent") or "-"
        with open(f"{home}/requests.log", "a") as f:
            f.write(f"{self.command} {self.path} {agent} {body}\n")

    def answer(self, status, body=b""):
        self.send_response(status)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        self.log()
        self.answer(200, read("feed.json").encode())

    def do_POST(self):
        self.log(self.rfile.read(int(self.headers.get("content-length") or 0)).decode())
        self.answer(204 if self.path == "/v1/ping" else int(read("status")))

    def log_message(self, *_args):
        pass

HTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
smoke_on_exit kill "$!"
an_listening() { python3 -c "import socket, sys; s = socket.socket(); s.settimeout(0.2); sys.exit(s.connect_ex(('127.0.0.1', $AN_PORT)) != 0)"; }
poll 5 an_listening || fail "the stand-in collector never came up"

# an_launch HOME [VAR=VALUE…] — the app on config home HOME, asking the stub.
an_launch() {
	local home="$1"
	shift
	launch "$S225" 100 40 "env $CFG_ENV_NOHIST ALTER_ZERO_CONFIG_DIR=$AN/$home ALTER_ZERO_TELEMETRY=1 ALTER_ZERO_TELEMETRY_URL=http://127.0.0.1:$AN_PORT/v1/ping NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_STARTUP_DELAY_MS=1000 ALTER_ZERO_CHUNK_DELAY_MS=1 $* $BIN"
}
an_quit() {
	submit "$S225" "/quit"
	wait_gone 5 "$S225" || fail "the app did not quit"
}
# How many requests the log holds for a path, and the last body sent to it.
an_asked() { grep -cF " $1 " "$AN_LOG"; }
an_body() { grep -F " $1 " "$AN_LOG" | tail -1 | cut -d' ' -f4-; }
# an_sent COUNT — COUNT answers have reached the stub.
an_sent() { [ "$(an_asked /v1/answers)" -ge "$1" ]; }
# an_outcome HOME ID — what announcements.json says became of ID.
an_outcome() {
	python3 - "$AN/$1/announcements.json" "$2" <<'PY' 2>/dev/null
import json, sys
file = json.load(open(sys.argv[1]))
print(next((r.get("outcome", "waiting") for r in file["records"] if r["id"] == sys.argv[2]), "unknown"))
PY
}
an_became() { [ "$(an_outcome "$1" "$2")" = "$3" ]; }
# an_words CAPTURE — its words on one line, for what may wrap.
an_words() { tr -s ' \n' ' ' <<<"$1"; }
AN_POLL="  ● Alter Zero asks: What should we build next?  /announcements to answer"
AN_YESNO="  ● Alter Zero asks: Do you work over SSH?  /announcements to answer"
AN_TEXT="  ● Alter Zero asks: What slows you down?  /announcements to answer"
AN_THANKS="Answer sent — thank you"

# 1. The first launch ever: the telemetry notice first, then the newest
#    question on one line right over the box. It takes no key — what is typed
#    lands in the box under it, and the line stays where it is.
an_launch home
an_first="$(wait_pane 10 "$S225" -Fx "$AN_POLL")" || fail "the line never came up"
dump "the first launch" "$an_first"
expect_has "$an_first" -F "sends one anonymous ping a day" "the notice is not there before the line"
an_row="$(grep -nFx "$AN_POLL" <<<"$an_first" | cut -d: -f1)"
expect_has "$(sed -n "$((an_row + 1))p" <<<"$an_first")" -E '^(─)+$' "the line is not right over the box"
expect_eq "$(an_asked /v1/announcements)" "1" "the feed was not asked for once"
type_text "$S225" "hello"
an_typing="$(wait_pane 5 "$S225" -E '^❯ hello$')" || fail "what was typed did not reach the box"
expect_eq "$(grep -nFx "$AN_POLL" <<<"$an_typing" | cut -d: -f1)" "$an_row" "typing moved the line"

# 2. It is gone while a turn runs, and back after it.
keys "$S225" Enter
wait_for 5 "$S225" -F "${VERB_TURN1}…" || fail "the turn never started"
expect_lacks "$(pane "$S225")" -Fx "$AN_POLL" "the line is up over a running turn"
wait_summaries 15 "$S225" 1 >/dev/null || fail "the turn never ended"
wait_for 5 "$S225" -Fx "$AN_POLL" || fail "the line did not come back after the turn"

# 3. The page: who asks, the answers, and what an answer sends. None of them
#    is highlighted, so a second Enter sends nothing. ↓ twice and Enter send
#    the second row, and the next question takes the page.
submit "$S225" "/announcements"
an_page="$(wait_pane 5 "$S225" -F "A question from the Alter Zero team · 1 of 3")" || fail "the page never opened"
dump "a poll" "$an_page"
expect_has "$an_page" -F "    1. Voice input" "an answer is highlighted before one is chosen"
expect_has "$an_page" -F "4. Something else, in my own words" "the poll lacks its own-words row"
expect_has "$an_page" -F "Sent with your answer: your country, " "the page does not say what is sent"
expect_has "$(an_words "$an_page")" -F "No name, no install id." "the page does not say what is not"
keys "$S225" Enter
wait_for 5 "$S225" -F "Choose an answer first" || fail "Enter with nothing chosen did not ask for an answer"
expect_eq "$(an_asked /v1/answers)" "0" "Enter sent an answer nobody chose"
keys "$S225" Down Down
wait_for 5 "$S225" -F "  ❯ 2. Vim keys" || fail "↓ did not move"
keys "$S225" Enter
poll 5 an_sent 1 || fail "the answer was not sent"
an_page="$(wait_pane 5 "$S225" -F "Do you work over SSH?")" || fail "the next question did not take the page"
dump "a yes or no" "$an_page"
expect_has "$an_page" -F "A question from the Alter Zero team · 2 of 3" "the next question did not keep its place"
expect_has "$an_page" -F "$AN_THANKS" "nothing says the answer arrived"
expect_has "$an_page" -F "    y  Yes" "a yes or no is not answered by its letters"
python3 - "$(an_body /v1/answers)" "$AN/home/telemetry.json" "$AN/home/announcements.json" <<'PY' || fail "the answer is not the promised shape: '$(an_body /v1/answers)'"
import json, re, sys
body, telemetry, mine = json.loads(sys.argv[1]), json.load(open(sys.argv[2])), json.load(open(sys.argv[3]))
required = {"v", "announcement", "response", "choices", "version", "os", "arch", "distro"}
assert required <= set(body) <= required | {"os_version"}, body
assert body["announcement"] == "poll00000001" and body["choices"] == [1], body
assert re.fullmatch(r"[0-9a-f]{32}", body["response"]), body
# Nothing in it says which install this is.
assert telemetry["install_id"] not in sys.argv[1], body
assert mine["records"][0]["response"] == body["response"], mine
PY
an_became home poll00000001 answered || fail "the file does not say the poll was answered"

# 4. Tab adds words to a yes or no, and the letter sends both.
keys "$S225" Tab
wait_for 5 "$S225" -F "Add a comment" || fail "Tab did not open the comment"
type_text "$S225" "from a laptop"
wait_for 5 "$S225" -F "❯ from a laptop" || fail "the comment did not take the keys"
keys "$S225" Escape
wait_for 5 "$S225" -F "y or n to answer" || fail "Esc did not go back to the answers"
type_text "$S225" "n"
poll 5 an_sent 2 || fail "n did not send"
expect_has "$(an_body /v1/answers)" -F '"choices":[1],"text":"from a laptop"' "the comment did not go with the answer"

# 5. A question for words opens on its field: two lines of them, sent whole.
#    The collector turns the first try down. The page says so and keeps the
#    words, and the second try goes under the same response id, so it is one
#    answer. With nothing left to ask the page closes.
wait_for 5 "$S225" -F "What slows you down?" || fail "the last question did not take the page"
type_text "$S225" "the docs"
keys "$S225" C-j
type_text "$S225" "and the tests"
an_reply="$(wait_pane 5 "$S225" -F "    and the tests")" || fail "the reply did not take two lines"
dump "a reply" "$an_reply"
echo 500 >"$AN_STATUS"
keys "$S225" Enter
an_refused="$(wait_pane 5 "$S225" -F "Couldn't send it: the server answered 500")" || fail "a refused answer said nothing"
expect_has "$an_refused" -F "❯ the docs" "the words went with the refusal"
an_refused_as="$(an_body /v1/answers | grep -oE '"response":"[0-9a-f]+"')"
echo 204 >"$AN_STATUS"
keys "$S225" Enter
poll 5 an_sent 4 || fail "the second try was not sent"
expect_has "$(an_body /v1/answers)" -F '"text":"the docs\nand the tests"' "the two lines did not arrive whole"
expect_has "$(an_body /v1/answers)" -F "$an_refused_as" "the second try is another answer"
an_done="$(wait_pane 5 "$S225" -E "$FOOTER_RE")" || fail "the page did not close after the last answer"
dump "all answered" "$an_done"
expect_lacks "$an_done" -F "Alter Zero asks:" "a line is up with everything answered"
an_quit

# 6. A launch later the same day: no line for what was answered, and the
#    collector is not asked again until the page opens. The page still has
#    them, with the answer that was given marked, and Esc only puts it away.
an_feeds="$(an_asked /v1/announcements)"
expect_eq "$an_feeds" "2" "the page did not ask for news as it opened"
an_launch home
sleep 1
expect_lacks "$(pane "$S225")" -F "Alter Zero asks:" "an answered question came back"
expect_eq "$(an_asked /v1/announcements)" "$an_feeds" "the feed was asked for twice in a day"
expect_eq "$(an_asked /v1/ping)" "1" "the ping went twice in a day"
submit "$S225" "/announcements"
an_again="$(wait_pane 5 "$S225" -F "Sending again changes your")" || fail "the answered poll does not say it can be changed"
dump "answered before" "$an_again"
expect_has "$an_again" -F "❯ 2. Vim keys ✔" "the answer that was given is not marked"
keys "$S225" Escape
wait_for 5 "$S225" -E "$FOOTER_RE" || fail "Esc did not close the page"
an_became home poll00000001 answered || fail "looking at an answer took it back"
an_quit

# 7. Someone who would rather not: Esc puts a question away and sends
#    nothing, and Ctrl+C leaves one waiting, its line still up.
an_launch skips
wait_for 10 "$S225" -Fx "$AN_POLL" || fail "the line never came up in a second home"
submit "$S225" "/announcements"
wait_for 5 "$S225" -F "1 of 3" || fail "the page never opened in a second home"
keys "$S225" Escape
wait_for 5 "$S225" -F "Do you work over SSH?" || fail "the next question did not follow a skipped one"
an_became skips poll00000001 skipped || fail "the file does not say the poll was skipped"
keys "$S225" C-c
wait_for 5 "$S225" -Fx "$AN_YESNO" || fail "Ctrl+C did not leave the question waiting"
expect_eq "$(an_asked /v1/answers)" "4" "skipping sent something"
an_quit

# 8. Who never hears of it. With telemetry off, or DO_NOT_TRACK set over a
#    telemetry forced on, the collector gets no request at all and
#    /announcements says why. With announcements alone turned off the ping
#    still goes.
an_before="$(wc -l <"$AN_LOG")"
an_feeds="$(an_asked /v1/announcements)"
for an_off in ALTER_ZERO_TELEMETRY=0 DO_NOT_TRACK=1; do
	an_launch silent "$an_off"
	submit "$S225" "/announcements"
	wait_for 5 "$S225" -F "Announcements need telemetry, and it is off" || fail "$an_off: /announcements does not say why it can't open"
	an_quit
done
expect_eq "$(wc -l <"$AN_LOG")" "$an_before" "something was sent with telemetry off"
an_pinged() { [ "$(an_asked /v1/ping)" -ge "$1" ]; }
an_launch muted ALTER_ZERO_ANNOUNCEMENTS=0
poll 5 an_pinged 3 || fail "the ping stopped with the announcements"
submit "$S225" "/announcements"
wait_for 5 "$S225" -F "ALTER_ZERO_ANNOUNCEMENTS turned announcements off" || fail "/announcements does not name what turned it off"
expect_eq "$(an_asked /v1/announcements)" "$an_feeds" "the feed was asked for with announcements off"
an_quit

# 9. Turned off for good in the file, they come back for the one run whose
#    variable asks for them, and the file still says off after it.
mkdir -p "$AN/saved"
echo '{"enabled": false}' >"$AN/saved/announcements.json"
an_launch saved ALTER_ZERO_ANNOUNCEMENTS=1
wait_for 10 "$S225" -Fx "$AN_POLL" || fail "ALTER_ZERO_ANNOUNCEMENTS=1 did not outrank the saved off"
an_quit
expect_has "$(cat "$AN/saved/announcements.json")" -F '"enabled": false' "a run's variable was saved"
