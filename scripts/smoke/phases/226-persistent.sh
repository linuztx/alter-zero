#!/usr/bin/env bash
# Phase 226 — /persistent: listed by the model or not there at all, the request and the notes it sends, sleeps that a key, a message and Esc end, a resume back into it, and a rewind in it

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Persistent mode (docs/llm/persistent-mode.md) is a switch the ChatGPT
# backend's own listing offers, as a speed tier is. Two halves. The offline
# dummy lists none, so its palette has no `/persistent`. Then two ChatGPT
# Codex models on a local stub (the token mint, the `/models` catalog and the
# Responses stream): one lists the mode, one does not. The session starts on a
# config.json written BEFORE the mode was read, so the launch must ask the
# listing once and learn it. `/persistent` must then turn the mode on (toast,
# footer), and the next turn must ask for it as codex does: effort `disabled`,
# the model's own instructions, out of its record, ahead of the message, and a
# `sleep` tool. A session that knows of the mode from the file alone has to ask
# the listing for those as the mode goes on. The record gives its turns time as
# well, so each opens on a deadline and is given a new one as it runs on, until
# the mode goes off or a model with no such budget takes over. The stub's model
# sleeps for minutes at a time, so what ends each wait is the app: Ctrl+B, a
# message sent mid-turn, and in a resumed session Esc. That message answers a
# question the model asked with the mode's other tool, from a turn that went on. Turning it off must
# bring back the level behind it and tell the model so without touching what
# was already sent. config.json never hears of any of it, so a new session
# starts out of the mode, while `--continue` comes back in it, another
# conversation resumed from there does not take it over, and a switch to the
# model that does not list it leaves it.

# ---- half one: a model that does not list it has no such command ----
# Its conversation is one to resume further down: the demo's file names no
# model to go back to.
P_DIR="$(work_dir)"
S226="${S}_none"
launch -c "$P_DIR" "$S226" 80 24 "$APP_ABS"
submit "$S226" "!echo aside"
wait_for 10 "$S226" -E "⎿ +aside" || fail "the demo's shell turn never ran"
type_text "$S226" "/persistent"
none="$(wait_pane 5 "$S226" -F "No matching commands")"
dump "the dummy's palette on /persistent" "$none"
expect_has "$none" -F "No matching commands" "the dummy's palette offered /persistent"
tmux kill-session -t "$S226" 2>/dev/null

# ---- half two: a model that lists it ----
S226B="${S}_persistent"
P_LOG="$SMOKE_TMP/persistent.log"
P_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
# What the phase tells the stub, a file for each.
P_FLAGS="$(mktemp -d "$SMOKE_TMP/flags.XXXXXX")"
python3 - "$P_PORT" "$P_LOG" "$P_FLAGS" <<'PY' &
import base64, json, os, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

port, log, flags = int(sys.argv[1]), sys.argv[2], sys.argv[3]

def told(flag):
    return os.path.exists(os.path.join(flags, flag))

def b64url(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()

# An access token whose claims name the seat; the app never verifies the
# signature (docs/providers/chatgpt.md), only reads the payload.
claims = {
    "https://api.openai.com/auth": {"chatgpt_account_id": "acct-226", "chatgpt_plan_type": "pro"},
    "exp": 4102444800,
}
jwt = ".".join([b64url(b'{"alg":"none"}'), b64url(json.dumps(claims).encode()), b64url(b"sig")])

# The catalog, in the record's own shape: the mode is a level among the
# levels, one model of the three does not name it, and what the model is told in
# it is beside them. The window grows by a thousand tokens with every look at the
# listing, so config.json says which look the app has taken in. Told
# to, it says the same again, as a real one does.
def model(slug, levels, window, **messages):
    return {"slug": slug, "display_name": slug, "context_window": window,
            "input_modalities": ["text", "image"], "default_reasoning_level": "medium",
            "supported_reasoning_levels": [{"effort": e, "description": d} for e, d in levels],
            "model_messages": messages}

LADDER = [("low", "Quick replies"), ("medium", "Everyday tasks"), ("high", "Complex problems")]
TOLD = "Keep at it until it is done.\n\nCall `update_up_next` before sleep.\n\nUse sleep between checks."
# A day for every turn, and another once one has run for two seconds.
BUDGET = {"budget_seconds": 86400, "refresh_interval_seconds": 2,
          "instructions": "Use your 24-hour time budget fully.",
          "deadline_template": "The task deadline is {{ deadline }}."}
TWINS = "Hold on to it until it is done.\n\nUse sleep between checks."
looks = window = 0

def catalog():
    global looks, window
    looks += 1
    if not told("same"):
        window = 271000 + 1000 * looks
    return {"models": [
        model("gpt-stub-long", LADDER + [("persistent", "Keep working on long-running tasks")],
              window, persistent_instructions=TOLD, persistent_turn_budget=BUDGET),
        model("gpt-stub-plain", LADDER, window),
        model("gpt-stub-twin", LADDER + [("persistent", "Keep working on long-running tasks")],
              window, persistent_instructions=TWINS),
    ]}

def sse(frames):
    return "".join(f"data: {json.dumps(frame)}\n\n" for frame in frames).encode()

def text(*messages):
    """A reply, each of its messages an item of its own."""
    frames = []
    for slot, words in enumerate(messages):
        item = {"type": "message", "id": f"msg_{slot}", "role": "assistant", "content": []}
        frames += [{"type": "response.output_item.added", "output_index": slot, "item": item},
                   {"type": "response.output_text.delta", "output_index": slot, "delta": words}]
    return frames

def call(number, slot, name, **arguments):
    call = {"type": "function_call", "id": f"fc_{number}", "call_id": f"call_{number}",
            "name": name, "arguments": json.dumps(arguments)}
    return [{"type": "response.output_item.added", "output_index": slot, "item": dict(call, arguments="")},
            {"type": "response.output_item.done", "output_index": slot, "item": call}]

def sleep(number, seconds):
    return call(number, 1, "sleep", seconds=seconds)

def tell(number, message):
    return call(number, 0, "send_message_to_user_async", message=message)

# What the model does on each request of the phase, in order.
SCRIPT = [
    text("Checking the build every few minutes.") + sleep(1, 600),
    tell(4, "Two steps are left.\n\n**Deploy it once it passes?**") + sleep(2, 3600),
    text("The build passed.", "The deploy comes next."),
    text("You are welcome."),
    text("On it."),
    text("Never mind then."),
    text("Right away."),
    sleep(3, 7200),
    text("Still on it."),
    text("Here it is."),
    text("Nothing left to watch."),
    text("None yet."),
    text("It went well."),
    text("Once more it is."),
    text("Watching the release."),
    text("Watching it still."),
]
USAGE = {"input_tokens": 12000, "output_tokens": 5, "total_tokens": 12005}
asked = 0

class Stub(BaseHTTPRequestHandler):
    def record(self, body):
        with open(log, "a") as f:
            f.write(json.dumps({"method": self.command, "path": self.path, "body": body}) + "\n")

    def do_POST(self):
        global asked
        body = self.rfile.read(int(self.headers.get("content-length") or 0)).decode()
        self.record(body)
        if self.path == "/oauth/token":
            self.reply(200, {"access_token": jwt, "refresh_token": "rt-226"})
        elif self.path.startswith("/responses"):
            frames = SCRIPT[asked] if asked < len(SCRIPT) else text("Done.")
            asked += 1
            data = sse(frames + [{"type": "response.completed",
                                  "response": {"status": "completed", "usage": USAGE}}])
            self.send_response(200)
            self.send_header("content-type", "text/event-stream")
            self.send_header("content-length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
        else:
            self.reply(404, {})

    def do_GET(self):
        self.record("")
        if self.path.startswith("/models") and told("broken"):
            self.reply(500, {})
        elif self.path.startswith("/models"):
            while told("hold"):
                time.sleep(0.02)
            self.reply(200, catalog())
        elif self.path.startswith("/other/models"):
            # The other provider's listing answers once the phase says so.
            while not told("answer-now"):
                time.sleep(0.02)
            self.reply(200, {"data": [{"id": "other-1"}]})
            self.record("answered")
        else:
            self.reply(404, {})

    def reply(self, status, obj):
        data = json.dumps(obj).encode()
        self.send_response(status)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_args):
        pass

ThreadingHTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
P_SERVER=$!
smoke_on_exit kill "$P_SERVER"
for _ in $(seq 1 30); do # wait for the stub to listen
	if python3 -c "import socket, sys; s = socket.socket(); s.settimeout(0.2); sys.exit(0 if s.connect_ex(('127.0.0.1', $P_PORT)) == 0 else 1)" 2>/dev/null; then
		break
	fi
	sleep 0.1
done
P_BASE="http://127.0.0.1:$P_PORT"
P_PROVIDERS="$SMOKE_TMP/providers.toml"
cat >"$P_PROVIDERS" <<TOML
[providers.chatgpt_codex]
name = "ChatGPT Codex"
auth = "chatgpt_codex"
wire_api = "responses"
description = "Sign in with your ChatGPT Plus/Pro account"
api_key_env = "CHATGPT_CODEX_REFRESH_TOKEN"

[providers.chatgpt_codex.kwargs]
api_base = "$P_BASE"

[providers.other]
name = "Other"

[providers.other.kwargs]
api_base = "$P_BASE/other"
TOML
# What an older build left behind: everything about the model known but
# whether it lists the mode, which nothing asked then.
P_SETTINGS="$SMOKE_CFG/config.json"
cat >"$P_SETTINGS" <<'JSON'
{
  "provider": "chatgpt_codex",
  "model": "gpt-stub-long",
  "thinking": {"supported": true, "mode": "high", "efforts": ["low", "medium", "high"], "can_disable": true, "descriptions": {}},
  "vision": true,
  "context": 272000,
  "speed": {}
}
JSON
P_ENV="NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_OPENAI_ISSUER=$P_BASE ALTER_ZERO_PROVIDERS_FILE=$P_PROVIDERS CHATGPT_CODEX_REFRESH_TOKEN=rt-226"
P_APP="env $P_ENV $APP_ABS"
# looked N — wait until the app has taken in the Nth look at the listing (95% of
# the window it gave is what a prompt may fill).
looked() { poll 8 grep -q "\"context\": $(((271000 + 1000 * $1) * 95 / 100))" "$P_SETTINGS"; }
P_HIGH="$(footer_model_re 'gpt-stub-long high \(chatgpt-codex\)')"
P_ON="$(footer_model_re 'gpt-stub-long persistent \(chatgpt-codex\)')"
# A hook is told of every message the model sends the user, and takes its time.
cat >"$SMOKE_CFG/hooks.json" <<JSON
{"hooks": {"PostToolUse": [{"matcher": "SendUserMessage", "hooks": [
  {"type": "command", "command": "until [ -e '$P_FLAGS/heard' ]; do sleep 0.05; done"}]}]}}
JSON
launch -n -c "$P_DIR" "$S226B" 100 34 "env ALTER_ZERO_HOOKS=1 $P_APP"
trust_hooks "$S226B"

# The launch learns the mode from the listing and keeps it on file; the level
# the file chose stands, and nothing turns the mode on by itself.
if ! poll 10 grep -q '"can_persist": true' "$P_SETTINGS"; then
	fail "the launch never learned from the listing that the model has the mode"
fi
wait_for 8 "$S226B" -E "$P_HIGH" || fail "the session did not start on the saved level"

# The command: a row of its own, that Enter runs.
type_text "$S226B" "/persistent"
row="$(wait_pane 8 "$S226B" -E "${PALETTE_ROW}persistent +Keep working on long-running tasks")"
dump "the palette on /persistent" "$row"
expect_has "$row" -E "${PALETTE_ROW}persistent +Keep working on long-running tasks" "/persistent is not a row on a model that lists the mode"
keys "$S226B" Enter
on="$(wait_pane 8 "$S226B" -F "Persistent mode: on")"
dump "persistent mode on" "$on"
expect_has "$on" -F "Persistent mode: on — Keep working on long-running tasks" "the toast does not say the mode is on and what it is for"
expect_has "$on" -E "$P_ON" "the footer does not show the mode in the level's place"
expect_lacks "$on" -F "❯ /persistent" "/persistent was left in the composer or sent as a message"

# A turn that waits: the cell says it sleeps, and Ctrl+B ends the wait. A
# running cell's bullet blinks, so a capture can have it or the blank of it.
submit "$S226B" "watch the build until it passes"
asleep="$(wait_pane 15 "$S226B" -E "Sleeping… \(([2-9]|[1-9][0-9]+)s\)")"
dump "the first sleep" "$asleep"
expect_has "$asleep" -F "● Checking the build every few minutes." "what the model wrote beside its call is not on screen"
expect_has "$asleep" -E "^(●| ) Sleep\(10m\)" "the cell does not name the tool and how long it sleeps"
expect_has "$asleep" -E "⎿  Sleeping… \([0-9]+s\)" "the cell does not say it sleeps, and for how long already"
expect_lacks "$asleep" -F "Keep at it until it is done" "the instructions are on screen"
expect_lacks "$asleep" -F "task deadline" "the turn's deadline is on screen"
keys "$S226B" C-b
cut="$(wait_pane 10 "$S226B" -E "Woken after [0-9]+s: the user ended this wait")"
dump "Ctrl+B ended the first sleep" "$cut"
expect_has "$cut" -E "⎿  Woken after [0-9]+s: the user ended this wait" "Ctrl+B did not end the sleep"

# The model asks something, and that is on screen as a reply is before the hook
# is done with it.
told="$(wait_pane 10 "$S226B" -E "^  Deploy it once it passes\? *$")"
dump "a question that a hook still hears of" "$told"
expect_has "$told" -F "● Two steps are left." "what the model told the user waits for the hook"
expect_has "$told" -F "⎿  Waiting…" "the hook did not hold the next call up"
expect_lacks "$told" -F "SendUserMessage" "the message is on screen as a call while the hook runs"
: >"$P_FLAGS/heard"

# It sleeps again, for an hour: the turn runs on, with the question above it. The
# answer ends the wait.
asked="$(wait_pane 10 "$S226B" -E "⎿  Sleeping… \([0-9]+s\)")"
dump "a question from the middle of the turn" "$asked"
expect_has "$asked" -E "^(●| ) Sleep\(1h\)" "the turn did not go on after Ctrl+B, and after what it asked"
expect_has "$asked" -F "● Two steps are left." "what the model told the user is not on screen as a reply"
expect_has "$asked" -E "^  Deploy it once it passes\? *$" "its question is not on screen whole, as Markdown"
expect_lacks "$asked" -F "SendUserMessage" "the message is on screen as a call"
submit "$S226B" "yes, go ahead"
woken="$(wait_pane 15 "$S226B" -F "● The build passed.")"
dump "a message ended the second sleep" "$woken"
expect_has "$woken" -E "⎿  Woken after [0-9]+s by new input" "the message did not end the sleep"
expect_has "$woken" -F "❯ yes, go ahead" "the message is not in the conversation"
expect_has "$woken" -E "^  The deploy comes next\. *$" "the reply's second message does not start a paragraph"
wait_summaries 10 "$S226B" 1 || fail "the turn did not end on its answer"
# The turn read it behind the sleep it ended, so the conversation's file says
# what it answers.
P_ANSWER='"text":"yes, go ahead".*"answering":\["Two steps are left\. \*\*Deploy it once it passes\?\*\*"\]'
if ! poll 5 grep -rqsE "$P_ANSWER" "$SMOKE_SESSIONS"; then
	grep -rhs "yes, go ahead" "$SMOKE_SESSIONS" >&2
	fail "the conversation does not say what the message answered"
fi

# Off again: the level behind the mode is back, and the model is told.
type_text "$S226B" "/persistent"
back="$(wait_pane 5 "$S226B" -E "${PALETTE_ROW}persistent +Turn persistent mode off")"
expect_has "$back" -E "${PALETTE_ROW}persistent +Turn persistent mode off" "the row does not say what the command does now"
keys "$S226B" Enter
off="$(wait_pane 8 "$S226B" -F "Persistent mode: off")"
dump "persistent mode off" "$off"
expect_has "$off" -E "$P_HIGH" "leaving the mode did not bring back the level behind it"
submit "$S226B" "thanks"
wait_for 15 "$S226B" -F "● You are welcome." || fail "the turn after the mode went off never answered"
wait_summaries 10 "$S226B" 2 || fail "the turn after the mode went off did not end"

# On once more, then out: the conversation's own file keeps that.
type_text "$S226B" "/persistent"
wait_for 5 "$S226B" -E "${PALETTE_ROW}persistent +Keep working" || fail "/persistent is gone after a turn"
keys "$S226B" Enter
wait_for 8 "$S226B" -E "$P_ON" || fail "the mode did not come back on"
if ! poll 5 grep -rqs '"persistent_mode":true' "$SMOKE_SESSIONS"; then
	fail "the conversation's file does not record the mode"
fi
expect_file_lacks "$P_SETTINGS" -F 'persistent_mode' "config.json records the mode, so every new session would start in it"
submit "$S226B" "/quit"
wait_gone 5 "$S226B" || fail "/quit did not end the session"

# ---- a new session starts out of the mode ----
# It knows from the file that the model lists the mode, and asks nothing before
# the mode is on: then what the model is told in it. In a directory of its own,
# so the first conversation stays the newest where it was.
S226C="${S}_new"
launch -c "$(work_dir aside)" "$S226C" 100 30 "$P_APP"
fresh="$(wait_pane 8 "$S226C" -E "$P_HIGH")"
dump "a new session" "$fresh"
expect_has "$fresh" -E "$P_HIGH" "a new session did not start on the saved level"
type_text "$S226C" "/persistent"
wait_for 8 "$S226C" -E "${PALETTE_ROW}persistent +Keep working" || fail "a model known from the file to have the mode has no /persistent"
asked() { grep -c "\"$1\", \"path\": \"$2" "$P_LOG"; } # asked METHOD PATH — requests so far
expect_eq "$(asked GET /models)" 1 "the listing was asked again before the mode was on"
# A listing that fails holds nothing up: the app's own instructions do as well.
touch "$P_FLAGS/broken"
keys "$S226C" Enter
wait_for 8 "$S226C" -E "$P_ON" || fail "the mode did not come on in a new session"
submit "$S226C" "start on the report"
wait_for 15 "$S226C" -F "● On it." || fail "the turn after a listing that failed was never answered"
wait_summaries 10 "$S226C" 1 || fail "the turn after a listing that failed did not end"
# One that is slow is waited for: the message is on screen and its turn under
# way, and the request goes out with the answer. It says what the file has of the
# model already, and is news all the same: what the model is told is in no file.
rm "$P_FLAGS/broken"
touch "$P_FLAGS/hold" "$P_FLAGS/same"
submit "$S226C" "/clear"
wait_for 8 "$S226C" -E "$P_HIGH" || fail "/clear kept the mode in the new session"
type_text "$S226C" "/persistent"
wait_for 5 "$S226C" -E "${PALETTE_ROW}persistent +Keep working" || fail "/persistent is gone after /clear"
keys "$S226C" Enter
wait_for 8 "$S226C" -E "$P_ON" || fail "the mode did not come back on after /clear"
submit "$S226C" "and the summary"
waits="$(wait_pane 4 "$S226C" -F "esc to interrupt")"
dump "a turn that waits for the listing" "$waits"
expect_has "$waits" -F "❯ and the summary" "the message is not on screen while its turn waits"
expect_eq "$(asked POST /responses)" 5 "the request did not wait for what the model is told in the mode"
# Turned off meanwhile, the mode is off for this turn already, and nothing holds
# it up any more.
type_text "$S226C" "/persistent"
wait_for 5 "$S226C" -E "${PALETTE_ROW}persistent +Turn persistent mode off" || fail "/persistent is not there while a turn waits"
keys "$S226C" Enter
left="$(wait_pane 5 "$S226C" -F "Persistent mode: off")"
dump "the mode turned off while its turn waits" "$left"
expect_has "$left" -F "Persistent mode: off" "the switch was not confirmed while a turn waits"
expect_lacks "$left" -F "from the next turn" "the toast leaves the switch to the next turn, though this one goes out with it"
wait_for 15 "$S226C" -F "● Never mind then." || fail "the turn went on waiting for a mode it is not in"
wait_summaries 10 "$S226C" 1 || fail "the turn the mode was turned off for did not end"
type_text "$S226C" "/persistent"
wait_for 5 "$S226C" -E "${PALETTE_ROW}persistent +Keep working" || fail "/persistent does not turn the mode on again"
keys "$S226C" Enter
wait_for 8 "$S226C" -E "$P_ON" || fail "the mode did not come back on after that turn"
submit "$S226C" "then the appendix"
wait_for 4 "$S226C" -F "esc to interrupt" || fail "the next turn is not under way while it waits"
expect_eq "$(asked POST /responses)" 6 "the next request did not wait for what the model is told in the mode"
rm "$P_FLAGS/hold"
wait_for 15 "$S226C" -F "● Right away." || fail "the turn that waited was never answered"
wait_summaries 10 "$S226C" 2 || fail "the turn that waited did not end"
expect_eq "$(asked GET /models)" 3 "turning the mode on did not ask what the model is told in it"
rm "$P_FLAGS/same"
tmux kill-session -t "$S226C" 2>/dev/null

# ---- `--continue` comes back in it, collapsed view, and Esc ends a sleep ----
# Another session here went on at `low`, which is what the next new one starts
# at, whatever the conversation coming back was left on.
saved_level() { # saved_level [LEVEL] — what new sessions here start at, or make it LEVEL
	python3 - "$P_SETTINGS" "$P_DIR" "$@" <<'PY'
import json, os, sys
path, directory, *level = sys.argv[1:]
saved = json.load(open(path))
entry = saved["projects"][os.path.realpath(directory)]
if level:
    entry["thinking"]["mode"] = level[0]
    json.dump(saved, open(path, "w"), indent=2)
print(entry["thinking"]["mode"])
PY
}
expect_eq "$(saved_level)" high "the level new sessions start at moved on its own"
saved_level low >/dev/null
S226D="${S}_resumed"
P_QUIET="env $CFG_ENV_NOHIST ALTER_ZERO_VERBOSE=0 ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $P_ENV $BIN_ABS --continue"
launch -c "$P_DIR" "$S226D" 100 34 "$P_QUIET"
resumed="$(wait_pane 8 "$S226D" -E "$P_ON")"
dump "the conversation resumed" "$resumed"
expect_has "$resumed" -E "$P_ON" "the conversation did not come back in the mode it was left in"
looked 3 || fail "a session resumed in the mode did not ask what the model is told in it"
expect_eq "$(saved_level)" low "resuming a conversation moved the level that new sessions start at"
submit "$S226D" "keep watching"
quiet="$(wait_pane 15 "$S226D" -F "● Sleeping…")"
dump "a sleep in the collapsed view" "$quiet"
expect_has "$quiet" -F "● Sleeping…" "the collapsed view does not say the turn sleeps"
expect_has "$quiet" -E "⎿  for 2h" "the collapsed view does not say how long it sleeps"
keys "$S226D" Escape
stopped="$(wait_pane 10 "$S226D" -iE "interrupted")"
dump "Esc ended the sleep" "$stopped"
expect_has "$stopped" -iE "interrupted" "Esc did not end a turn that sleeps"
expect_lacks "$stopped" -E "^(●| ) Sleeping…" "the sleep is still on screen after Esc"

# A rewind takes the message and, with it, the note that stood ahead of it: what
# the page keeps of the conversation ends above both. Sent again, the message
# brings the note again.
keys "$S226D" Escape
wait_for 5 "$S226D" -F "esc again to edit previous message" || fail "Esc never armed a rewind in the mode"
keys "$S226D" Escape
wait_for 5 "$S226D" -F "enter to edit message" || fail "Esc Esc never opened the preview in the mode"
keys "$S226D" Enter
rewound="$(wait_pane 10 "$S226D" -E "^❯ keep watching")"
dump "rewound to the message of that turn" "$rewound"
expect_has "$rewound" -E "^❯ keep watching" "the message did not come back to the composer"
expect_has "$rewound" -F "● You are welcome." "the conversation above the message is gone"
expect_lacks "$rewound" -iE "interrupted" "the turn rewound away is still on screen"
expect_has "$rewound" -E "$P_ON" "the rewind took the conversation out of the mode"
keys "$S226D" Enter
wait_for 15 "$S226D" -F "● Still on it." || fail "the message sent again was never answered"
wait_summaries 10 "$S226D" 3 -S - >/dev/null || fail "the turn of the message sent again did not end"

# The mode is the conversation's, not the session's. One that was never in it is
# taken up on the model the session has, at its level; the first comes back in it.
take_up() { # take_up SEARCH FIRST_MESSAGE — in /resume
	submit "$S226D" "/resume"
	wait_for 10 "$S226D" -F "Resume a previous session" || fail "/resume did not open the picker for $2"
	type_text "$S226D" "$1"
	wait_for 5 "$S226D" -F "$2" || fail "the picker does not find $2"
	keys "$S226D" Enter
	wait_for 10 "$S226D" -E "^  ◆ gpt-stub-long" || fail "the picker did not close on $2"
}
take_up "aside" "echo aside"
other="$(wait_pane 10 "$S226D" -E "$P_HIGH")"
dump "another conversation, resumed from one in the mode" "$other"
expect_has "$other" -F "! echo aside" "the picker did not load the other conversation"
expect_has "$other" -E "$P_HIGH" "a conversation that was never in the mode was resumed into it"
take_up "watch the build" "watch the build until it passes"
wait_for 10 "$S226D" -E "$P_ON" || fail "the conversation left in the mode did not come back in it"

# So /clear starts one out of it, and the one it put away keeps it, also when it
# is taken up from another in the mode.
submit "$S226D" "/clear"
cleared="$(wait_pane 10 "$S226D" -E "$P_HIGH")"
dump "after /clear" "$cleared"
expect_has "$cleared" -E "$P_HIGH" "/clear kept the mode for the new conversation"
submit "$S226D" "something small"
wait_for 15 "$S226D" -F "● Here it is." || fail "the new conversation was never answered"
wait_summaries 10 "$S226D" 1 || fail "the new conversation's turn did not end"
type_text "$S226D" "/persistent"
wait_for 5 "$S226D" -E "${PALETTE_ROW}persistent +Keep working" || fail "/persistent is gone after /clear"
keys "$S226D" Enter
wait_for 8 "$S226D" -E "$P_ON" || fail "the mode did not come on in the new conversation"
take_up "watch the build" "watch the build until it passes"
wait_for 10 "$S226D" -E "$P_ON" || fail "/clear took the mode from the conversation it put away"

# A model that does not list the mode leaves it, and has no such command.
submit "$S226D" "/model"
wait_for 10 "$S226D" -F "gpt-stub-plain" || fail "/model does not list the second model"
type_text "$S226D" "plain"
wait_for 5 "$S226D" -E "^  → gpt-stub-plain" || fail "the search did not land on the second model"
keys "$S226D" Enter
plain="$(wait_pane 10 "$S226D" -F "Switched model to gpt-stub-plain")"
dump "after the switch" "$plain"
expect_has "$plain" -E "$(footer_model_re 'gpt-stub-plain medium \(chatgpt-codex\)')" "the mode came along to a model that does not list it"
submit "$S226D" "anything else?"
wait_for 15 "$S226D" -F "● Nothing left to watch." || fail "the second model never answered"
type_text "$S226D" "/persistent"
wait_for 5 "$S226D" -F "No matching commands" || fail "/persistent is still offered on a model that does not list the mode"
tmux kill-session -t "$S226D" 2>/dev/null

# ---- in the mode with no tools ----
# No turn runs in it then, and the conversation keeps it for when they are back.
# This is the one `/clear` started above, left in the mode and told nothing of it.
small="$(grep -rl "something small" "$SMOKE_SESSIONS" | sed -nE 's/.*T[0-9]{2}(-[0-9]{2}){2}-(.*)\.jsonl$/\2/p' | head -1)"
ask_once() { # ask_once ENV PROMPT — headless, in that conversation
	(cd "$P_DIR" && env $CFG_ENV_NOHIST $P_ENV $1 "$BIN_ABS" -p "$2" --resume "$small" 2>"$SMOKE_TMP/printed.err")
}
expect_eq "$(ask_once ALTER_ZERO_TOOLS=0 "any news?")" "None yet." "a run without tools did not print its answer"

# ---- in the mode on a model out of the environment ----
# It stands over the model of a conversation taken up again, and not over the
# mode that was left in. No file says anything of this one, so whether it has the
# mode is the listing's to say, and the first turn waits to hear.
P_PIN="ALTER_ZERO_PROVIDER=chatgpt_codex ALTER_ZERO_MODEL=gpt-stub-twin"

# A headless run waits for it before it asks.
touch "$P_FLAGS/hold"
looks="$(asked GET /models)"
looked_again() { [ "$(asked GET /models)" -gt "$looks" ]; }
ask_once "$P_PIN" "how did it go?" >"$SMOKE_TMP/printed" &
printed=$!
smoke_on_exit kill "$printed"
poll 10 looked_again || fail "the headless run never asked about its model"
rm "$P_FLAGS/hold"
wait "$printed" || fail "the headless run failed: $(cat "$SMOKE_TMP/printed.err")"
expect_eq "$(cat "$SMOKE_TMP/printed")" "It went well." "the headless run did not print its answer"

# So does a turn on screen.
S226F="${S}_pinned"
P_TWIN_ON="$(footer_model_re 'gpt-stub-twin persistent \(chatgpt-codex\)')"
touch "$P_FLAGS/hold"
launch -c "$P_DIR" "$S226F" 100 34 "env $P_PIN $P_APP --resume $small"
wait_for 8 "$S226F" -E "$(footer_model_re 'gpt-stub-twin \(chatgpt-codex\)')" || fail "the session did not start on the model the environment names"
submit "$S226F" "once more"
unsaid="$(wait_pane 4 "$S226F" -F "esc to interrupt")"
dump "a turn that waits to hear of its model" "$unsaid"
expect_has "$unsaid" -F "❯ once more" "the message is not on screen while its turn waits"
expect_eq "$(asked POST /responses)" 13 "the request did not wait to hear whether its model has the mode"
rm "$P_FLAGS/hold"
pinned="$(wait_pane 10 "$S226F" -E "$P_TWIN_ON")"
dump "the conversation in its mode on that model" "$pinned"
expect_has "$pinned" -E "$P_TWIN_ON" "the conversation lost its mode to a model that has it"
wait_for 15 "$S226F" -F "● Once more it is." || fail "the turn that waited was never answered"
wait_summaries 10 "$S226F" 4 || fail "the turn that waited did not end"

# The conversation goes on naming its own model, and is out of the mode once it
# was turned off, on whatever model that was.
type_text "$S226F" "/persistent"
wait_for 5 "$S226F" -E "${PALETTE_ROW}persistent +Turn persistent mode off" || fail "/persistent is not there on that model"
keys "$S226F" Enter
wait_for 8 "$S226F" -E "$(footer_model_re 'gpt-stub-twin medium \(chatgpt-codex\)')" || fail "the mode did not go off on that model"
submit "$S226F" "/quit"
wait_gone 5 "$S226F" || fail "/quit did not end the session on that model"
launch -c "$P_DIR" "$S226F" 100 34 "$P_APP --resume $small"
own="$(wait_pane 8 "$S226F" -E "^  ◆ gpt-stub")"
dump "that conversation, back on its own model" "$own"
expect_has "$own" -E "$P_HIGH" "the conversation did not come back on its model, out of the mode it was taken out of"
tmux kill-session -t "$S226F" 2>/dev/null

# ---- a model picked from a list an older build kept ----
# Such a list says nothing of the mode, so the pick asks, and the command is there
# without a refresh or a restart. This session was launched on another provider's
# model and asked about that one first. The answer comes late, when the session
# has moved on, and must not pass for the one the pick waits for.
python3 - "$SMOKE_CFG/model-cache/chatgpt_codex.json" <<'PY' || fail "the kept list is not what a pick reads"
import json, sys
kept = json.load(open(sys.argv[1]))
for row in kept["models"]:
    if row["id"] != "gpt-stub-plain":
        del row["reasoning"]["can_persist"]
json.dump(kept, open(sys.argv[1], "w"))
PY
S226E="${S}_older"
launch -c "$P_DIR" "$S226E" 100 34 \
	"env ALTER_ZERO_PROVIDER=other ALTER_ZERO_MODEL=other-1 OTHER_API_KEY=k-226 $P_APP"
wait_for 8 "$S226E" -E "$(footer_model_re 'other-1 \(other\)')" || fail "the session did not start on the other provider's model"
pick() { # pick SEARCH ID — in /model
	submit "$S226E" "/model"
	wait_for 10 "$S226E" -F "gpt-stub-$1" || fail "/model does not list $2"
	type_text "$S226E" "$1"
	wait_for 5 "$S226E" -E "^  → $2" || fail "the search did not land on $2"
	keys "$S226E" Enter
	wait_for 10 "$S226E" -F "Switched model to $2" || fail "the switch to $2 did not happen"
}
pick plain gpt-stub-plain
touch "$P_FLAGS/answer-now"
poll 10 grep -q '"body": "answered"' "$P_LOG" || fail "the launch never asked about the model it started on"
pick long gpt-stub-long
older="$(wait_pane 8 "$S226E" -E "$(footer_model_re 'gpt-stub-long medium \(chatgpt-codex\)')")"
dump "a model picked from an older list" "$older"
type_text "$S226E" "/persistent"
wait_for 8 "$S226E" -E "${PALETTE_ROW}persistent +Keep working" || fail "a model picked from an older list has no /persistent"
expect_file_has "$P_SETTINGS" -F '"can_persist": true' "what the pick learned was not saved"
# In the mode by now, it stays there on another model from that list.
keys "$S226E" Enter
wait_for 8 "$S226E" -E "$P_ON" || fail "the mode did not come on on a model picked from an older list"
submit "$S226E" "watch the release"
wait_for 15 "$S226E" -F "● Watching the release." || fail "the turn on the first model was never answered"
wait_summaries 10 "$S226E" 1 || fail "the turn on the first model did not end"
pick twin gpt-stub-twin
kept="$(wait_pane 8 "$S226E" -E "$(footer_model_re 'gpt-stub-twin persistent \(chatgpt-codex\)')")"
dump "a second pick from that list, in the mode" "$kept"
expect_has "$kept" -E "$(footer_model_re 'gpt-stub-twin persistent \(chatgpt-codex\)')" "a pick from an older list took the mode from the conversation"
# From here on it works by the instructions of the model it is on now, which came
# with the listing's word that this one has the mode.
learned() {
	python3 - "$P_SETTINGS" <<-'PY'
		import json, sys
		saved = json.load(open(sys.argv[1]))
		sys.exit(saved["model"] != "gpt-stub-twin" or not saved["thinking"].get("can_persist"))
	PY
}
poll 8 learned || fail "the second pick never took in what the listing says of its model"
submit "$S226E" "and the next one"
wait_for 15 "$S226E" -F "● Watching it still." || fail "the turn on the second model was never answered"
wait_summaries 10 "$S226E" 2 || fail "the turn on the second model did not end"
tmux kill-session -t "$S226E" 2>/dev/null

# ---- the wire ----
python3 - "$P_LOG" "$SMOKE_ROOT/prompts/persistent.md" <<'PY' || fail "the requests were not what persistent mode sends"
import json, re, sys
from datetime import datetime, timedelta
entries = [json.loads(line) for line in open(sys.argv[1]) if line.strip()]
ours = open(sys.argv[2]).read().split("\n\n")[1].split("\n")[0]
turns = [json.loads(e["body"]) for e in entries if e["path"].startswith("/responses")]
assert len(turns) == 16, f"{len(turns)} turn requests"
(waiting, again, woken, after, broken, left, held, resumed, resent, cleared, switched, bare,
 printed, pinned, first, second) = turns

def said(body):
    """All the user's side of the request says, in order: this wire folds a
    note and the message after it into one entry."""
    return "\n\n".join(part.get("text", "") for item in body["input"]
                       if item.get("role") == "user" for part in item["content"])

def tools(body):
    return [tool.get("name") for tool in body.get("tools", [])]

# What the mode works with, offered in it alone.
TOOLS = {"current_time", "sleep", "send_message_to_user_async"}

def output(body, call):
    return next(item["output"] for item in body["input"]
                if item.get("type") == "function_call_output" and item["call_id"] == call)

# What the record has the model told, but for the paragraph about a tool this app
# does not have, and with the one it adds. What to make of a turn's time is a part
# of it, where the record gives turns any.
ON = ("Keep at it until it is done.\n\nUse sleep between checks.\n\n"
      "Use your 24-hour time budget fully.\n\nThis mode changes how long you work")
TWINS = "Hold on to it until it is done.\n\nUse sleep between checks.\n\nThis mode changes how long you work"
OFF = "Persistent mode is off for this conversation"
OPENS, CLOSES = '<alter_zero_internal_context source="persistent_mode">', "</alter_zero_internal_context>"
assert ours.startswith("Persistent mode is on"), ours

# A turn's deadline: the time it is, and the record's sentence, a day later.
DAY = r"(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d) [+-]\d\d:\d\d\."
DEADLINE = rf"{re.escape(OPENS)}\nIt is now \w+ {DAY}\nThe task deadline is \w+ {DAY}( This replaces the previous task deadline\.)?\n{CLOSES}"
NO_DEADLINE = "The task deadline given earlier no longer applies."

def deadlines(body):
    """Each deadline the request tells of: whether it replaces another."""
    given = list(re.finditer(DEADLINE, said(body)))
    assert len(given) == said(body).count("The task deadline is"), said(body)
    for one in given:
        now, due = (datetime.fromisoformat(one[group]) for group in (1, 2))
        assert due - now == timedelta(days=1), one[0]
    return [bool(one[3]) for one in given]

def one_turns(given):
    """A turn is given one as it opens, and each new one replaces the last."""
    return bool(given) and given == [False] + [True] * (len(given) - 1)

def timeless(body):
    return re.sub(rf"\w+ {DAY}", "<time>.", json.dumps(body["input"]))

# In the mode: codex's effort, its three tools, and the model's own instructions said
# once, right ahead of the message that opened the turn, in place of the app's.
for body in (waiting, again, woken, broken, held):
    assert body["reasoning"]["effort"] == "disabled", body["reasoning"]
    assert TOOLS <= set(tools(body)), tools(body)
for body in (waiting, again, woken):
    words = said(body)
    assert words.count(ON) == 1 and ours not in words, words
    assert words.index(OPENS) < words.index(ON), words
    assert f"{CLOSES}\n\nwatch the build until it passes" in words, words
# Where the listing failed, the app's own, which give a turn no time; where it was
# slow, the model's, right behind the message whose turn waited for them.
words = said(broken)
assert ours in words and ON not in words and deadlines(broken) == [], words
assert words.endswith(f"{CLOSES}\n\nstart on the report"), words
words = said(held)
assert words.count(ON) == 1 and ours not in words and one_turns(deadlines(held)), words
assert f"then the appendix\n\n{OPENS}" in words and words.endswith(CLOSES), words
# The turn had its deadline as it opened, and a new one behind the wait that
# outlasted the first.
assert one_turns(deadlines(waiting)) and one_turns(deadlines(again)), said(again)
assert len(deadlines(again)) > len(deadlines(waiting)), said(again)
assert said(again).endswith(CLOSES), said(again)
# Turned off before the request was out: at the level, with nothing to take back.
assert left["reasoning"]["effort"] == "high", left["reasoning"]
assert not TOOLS & set(tools(left)), tools(left)
assert said(left).endswith("and the summary") and OPENS not in said(left), said(left)
assert again["input"][:len(waiting["input"])] == waiting["input"], "the prefix moved"

# What the model reads of each wait: who ended it, and the time.
cut = output(again, "call_1")
assert cut.startswith("Woken after ") and "the user ended this wait. It is now " in cut, cut
assert " by new input. It is now " in output(woken, "call_2"), output(woken, "call_2")
# Of what it told the user it reads codex's answer, and of theirs what they wrote.
assert output(woken, "call_4") == '{"accepted":true}', output(woken, "call_4")
assert "yes, go ahead" in said(woken), said(woken)

# Out of it: the level behind the mode, none of its tools, and the line that
# takes the instructions back, with everything already sent left as it was.
assert after["reasoning"]["effort"] == "high", after["reasoning"]
assert not TOOLS & set(tools(after)), tools(after)
words = said(after)
assert words.count(ON) == words.count(OFF) == 1, words
assert words.index(ON) < words.index("yes, go ahead") < words.index(OFF), words
assert words.endswith(f"{CLOSES}\n\nthanks"), words
assert after["input"][:len(woken["input"])] == woken["input"], "the prefix moved"
answered = [part["text"] for item in after["input"]
            if item.get("role") == "assistant" for part in item["content"]]
assert answered[-1] == "The build passed.\n\nThe deploy comes next.", answered

# Resumed in it: said again, since the conversation was last told otherwise.
assert resumed["reasoning"]["effort"] == "disabled", resumed["reasoning"]
assert TOOLS <= set(tools(resumed)), tools(resumed)
words = said(resumed)
assert words.count(ON) == 2 and words.count(OFF) == 1, words
assert words.index(OFF) < words.rindex(ON), words
assert words.endswith(f"{CLOSES}\n\nkeep watching"), words
# With a deadline of its own, and none for it to replace: the mode took the last
# one along as it went off.
before = len(deadlines(after))
assert one_turns(deadlines(after)) and one_turns(deadlines(resumed)[before:]), words
# Sent again after the rewind, which left nothing of it or of its notes: the same,
# but for the time it is.
assert timeless(resent) == timeless(resumed), said(resent)

# After /clear: a conversation like any other, that never hears of the mode.
assert cleared["reasoning"]["effort"] == "high", cleared["reasoning"]
assert not TOOLS & set(tools(cleared)), tools(cleared)
assert OPENS not in said(cleared), said(cleared)

# With no tools to work with: at the level, and nothing said of the mode.
assert bare["reasoning"]["effort"] == "high", bare["reasoning"]
assert not tools(bare), tools(bare)
assert said(bare).endswith("any news?") and OPENS not in said(bare), said(bare)

# On the model that does not list it, out of it, and told so.
assert switched["model"] == "gpt-stub-plain", switched["model"]
assert switched["reasoning"]["effort"] == "medium", switched["reasoning"]
assert not TOOLS & set(tools(switched)), tools(switched)
words = said(switched)
assert words.count(OFF) == 2 and words.endswith(f"{CLOSES}\n\nanything else?"), words

# On a model only the environment names: in the mode the conversation was left
# in, though no file said that the model has it, and told so once, in the
# model's own words.
for body in (printed, pinned):
    assert body["model"] == "gpt-stub-twin", body["model"]
    assert body["reasoning"]["effort"] == "disabled", body["reasoning"]
    assert TOOLS <= set(tools(body)), tools(body)
    words = said(body)
    assert words.count(TWINS) == 1 and OFF not in words and ON not in words and ours not in words, words
assert said(printed).endswith(f"{CLOSES}\n\nhow did it go?"), said(printed)
assert said(pinned).endswith("once more"), said(pinned)

# Switched in the mode to another model that has it: told that one's own words, in
# the place of the first one's, with everything already sent left as it was.
assert (first["model"], second["model"]) == ("gpt-stub-long", "gpt-stub-twin"), second["model"]
assert second["reasoning"]["effort"] == "disabled", second["reasoning"]
words = said(second)
assert words.count(ON) == words.count(TWINS) == 1 and OFF not in words, words
replaces = (f"{OPENS}\nThese persistent mode instructions replace all earlier persistent mode instructions, "
            "with any time budget and deadline that came with them.\n\nHold on to it")
assert words.index(ON) < words.index(replaces), words
# That one gives a turn no time, so the first one's deadline went with its words.
assert one_turns(deadlines(first)) and deadlines(second) == deadlines(first), words
assert NO_DEADLINE not in words, words
assert words.endswith(f"{CLOSES}\n\nand the next one"), words
assert second["input"][:len(first["input"])] == first["input"], "the prefix moved"
print("ok: the effort, the tools, the notes and the deadlines of persistent mode")
PY

# One look at the listing for each thing that needed one: the launch that had
# never asked about the mode, the mode turned on in a new session, twice, since
# the first look failed, the conversation resumed in it at launch and from
# another, the /model page, the model out of the environment, on screen and
# headless, and the two picks from the older list.
expect_eq "$(asked GET /models)" 10 "the listing was not fetched once for each thing that needed it"
