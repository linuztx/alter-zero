#!/usr/bin/env bash
# Phase 222 — fast mode on the Messages API: offered though no listing names it, paused by a limit, turned off by a refusal

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# docs/llm/fast-mode.md on the wire Phase 117 does not drive: the Messages
# API, whose listing says nothing of speed, so the app's own table is what
# offers `/fast` there. A stub stands in for the API and logs the speed each
# request asked for; what the screen says and what went over the wire are
# checked together, since a footer that claims a speed nothing is sent at is
# the bug this page is about. In order:
#   (a) a config.json from before fast mode came to these models holds the
#       "known to list no tier" marker for the active one, and `/fast` is
#       there all the same, with what it costs;
#   (b) on, the request asks for it, and the footer wears it;
#   (c) a request past the fast limit is answered at standard speed in the
#       same turn, nothing red in the transcript: a toast says for how long
#       and why, the footer goes to `fast paused`, and the next turn asks at
#       standard speed with nothing to be refused first;
#   (d) `/fast` twice ends the pause and tries again;
#   (e) `/fast` off while a turn runs reaches that turn's next request;
#   (f) a limit of zero is an account with no fast mode: answered at standard
#       speed, and off for good, on screen and in config.json;
#   (g) every switch is in the rollout, the refusal's own included;
#   (h) a conversation recorded before fast mode came to its model offers it
#       on resume;
#   (i) `/model` drops the speed on a model without fast mode, and brings
#       `/fast` with one that has it, out of a list an older version kept as
#       much as out of a new one;
#   (j) a headless run meets the same refusal: the answer on stdout, what
#       became of the speed on stderr.
S222="${S}_fastmsg"
FM_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
FM_LOG="$SMOKE_TMP/messages.log"
# What the stub is told as the phase goes: `refuse` holds how to answer the
# next fast request, and an answer waits for as long as `hold` exists, a
# list for as long as `hold-list` does.
FM_PLAY="$SMOKE_TMP/play"
mkdir -p "$FM_PLAY"
: >"$FM_LOG"
python3 - "$FM_PORT" "$FM_LOG" "$FM_PLAY" <<'PY' &
import json, os, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

port, log, play = int(sys.argv[1]), sys.argv[2], sys.argv[3]
refuse, hold, hold_list = (os.path.join(play, name) for name in ("refuse", "hold", "hold-list"))
lock = threading.Lock()
answers = 0

# Anthropic's own records, which have no word on speed: a model with fast mode
# and one without.
yes = {"supported": True}
RECORDS = [{
    "type": "model", "id": f"claude-opus-{version}", "display_name": name,
    "created_at": "2026-08-31T00:00:00Z", "max_input_tokens": 1000000, "max_tokens": 128000,
    "capabilities": {
        "image_input": yes,
        "effort": {"supported": True, "low": yes, "medium": yes, "high": yes},
        "thinking": {"supported": True, "types": {"adaptive": yes, "enabled": {"supported": False}}},
    },
} for version, name in (("5-5", "Claude Opus 5.5"), ("5-6", "Claude Opus 5.6"))]
# An account past its fast limit, and one that was never given any: the live
# API's two, which only the headers tell apart (docs/llm/fast-mode.md).
REFUSALS = {
    "limit": ({"anthropic-fast-input-tokens-limit": "4000000"}, "4000000"),
    "zero": ({"anthropic-fast-input-tokens-limit": "0", "x-should-retry": "true"}, "0"),
}

def note(line):
    with lock, open(log, "a") as f:
        f.write(line + "\n")

def wait_out(path):
    until = time.time() + 20
    while os.path.exists(path) and time.time() < until:
        time.sleep(0.05)

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith("/v1/models"):
            wait_out(hold_list)
            self.reply(200, {"data": RECORDS, "has_more": False})
        else:
            self.reply(404, {})

    def do_POST(self):
        global answers
        body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)))
        speed = body.get("speed", "standard")
        if speed == "fast" and os.path.exists(refuse):
            headers, limit = REFUSALS[open(refuse).read().strip()]
            os.remove(refuse)
            note(f"{speed} refused")
            self.reply(429, {"type": "error", "error": {
                "type": "rate_limit_error",
                "message": "This request would exceed your organization's rate limit of "
                           f"{limit} fast mode input tokens per minute."}}, headers)
            return
        note(f"{speed} taken")
        wait_out(hold)
        said = json.dumps(body["messages"][-1])
        if "read the note" in said and "tool_result" not in said:
            self.stream({"type": "tool_use", "id": "toolu_222", "name": "read", "input": {}},
                        {"type": "input_json_delta", "partial_json": json.dumps({"file_path": "note.txt"})},
                        "tool_use")
        else:
            with lock:
                answers += 1
                nth = answers
            self.stream({"type": "text", "text": ""},
                        {"type": "text_delta", "text": f"Answer {nth}."}, "end_turn")

    def stream(self, block, delta, stop):
        frames = [
            {"type": "message_start", "message": {
                "id": "msg_222", "type": "message", "role": "assistant", "model": RECORDS[0]["id"],
                "content": [], "stop_reason": None,
                "usage": {"input_tokens": 1200, "output_tokens": 1}}},
            {"type": "content_block_start", "index": 0, "content_block": block},
            {"type": "content_block_delta", "index": 0, "delta": delta},
            {"type": "content_block_stop", "index": 0},
            {"type": "message_delta", "delta": {"stop_reason": stop}, "usage": {"output_tokens": 6}},
            {"type": "message_stop"},
        ]
        data = "".join(f"event: {f['type']}\ndata: {json.dumps(f)}\n\n" for f in frames).encode()
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def reply(self, status, obj, headers={}):
        data = json.dumps(obj).encode()
        self.send_response(status)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        for name, value in headers.items():
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_args):
        pass

ThreadingHTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
smoke_on_exit kill "$!"
fm_listening() { python3 -c "import socket, sys; s = socket.socket(); s.settimeout(0.2); sys.exit(s.connect_ex(('127.0.0.1', $FM_PORT)))" 2>/dev/null; }
poll 5 fm_listening || fail "the stub never listened"

FM_PROVIDERS="$SMOKE_TMP/providers.toml"
cat >"$FM_PROVIDERS" <<TOML
[providers.anthropic]
name = "Anthropic"
wire_api = "anthropic"
api_key_env = "ANTHROPIC_API_KEY"

[providers.anthropic.extra_headers]
anthropic-version = "2023-06-01"

[providers.anthropic.kwargs]
api_base = "http://127.0.0.1:$FM_PORT/v1"
TOML
printf 'ANTHROPIC_API_KEY=not-a-real-key-222\n' >"$SMOKE_CFG/.env"
# The selection as a version without this saved it: `"speed": {}` is a model
# known to list no tier.
cat >"$SMOKE_CFG/config.json" <<'JSON'
{ "provider": "anthropic", "model": "claude-opus-5-5",
  "thinking": { "supported": true, "mode": "low", "efforts": ["low", "medium", "high"], "can_disable": false },
  "vision": true, "context": 1000000, "speed": {} }
JSON
FM_DIR="$(work_dir)"
printf 'a note\n' >"$FM_DIR/note.txt"
FM_ENV="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_PROVIDERS_FILE=$FM_PROVIDERS"
TERMS="Up to 2.5x speed, 2x the token price"
FAST_RE="$(footer_model_re 'claude-opus-5-5 low fast \(anthropic\)')"
STANDARD_RE="$(footer_model_re 'claude-opus-5-5 low \(anthropic\)')"
PAUSED_RE="$(footer_model_re 'claude-opus-5-5 low fast paused \(anthropic\)')"

# fm_since N — the speeds of the requests after the first N, on one row.
fm_since() { tail -n "+$(($1 + 1))" "$FM_LOG" | paste -sd, -; }
fm_count() { wc -l <"$FM_LOG" | tr -d ' '; }
# fm_run SESSION COMMAND — run a palette command.
fm_run() {
	type_text "$1" "$2"
	sleep 0.3
	keys "$1" Enter
}

# (a) `/fast` is offered, wearing its price.
launch -c "$FM_DIR" "$S222" 100 40 "$FM_ENV $APP_ABS"
wait_for 10 "$S222" -E "$STANDARD_RE" || fail "the saved selection did not come up at standard speed"
type_text "$S222" "/fast"
fm_row="$(wait_pane 5 "$S222" -E "${PALETTE_ROW}fast +$TERMS")" || fail "/fast is not offered, with its price, on a model saved as listing no tier"
dump "/fast on the Messages API" "$fm_row"

# (b) On: the toast, the footer, the request.
keys "$S222" Enter
fm_on="$(wait_pane 5 "$S222" -F "Speed: fast — $TERMS")" || fail "/fast did not say what it switched on"
dump "/fast on" "$fm_on"
expect_has "$fm_on" -E "$FAST_RE" "the footer does not wear the speed"
submit "$S222" "first"
wait_for 10 "$S222" -F "● Answer 1." || fail "the fast turn was never answered"
expect_eq "$(fm_since 0)" "fast taken" "the turn did not ask for its speed"

# (c) Past the limit: the same turn at standard speed, and the pause said.
sent="$(fm_count)"
echo limit >"$FM_PLAY/refuse"
submit "$S222" "second"
wait_for 10 "$S222" -F "● Answer 2." || fail "the turn refused its speed was never answered"
fm_paused="$(wait_pane 5 "$S222" -F "Fast mode paused for 1m: rate limit reached")" || fail "nothing said that fast mode is paused"
dump "a fast request past the limit" "$fm_paused"
expect_has "$fm_paused" -E "$PAUSED_RE" "the footer does not say the speed is paused"
expect_lacks "$fm_paused" -F "429" "the refusal reached the transcript"
expect_eq "$(fm_since "$sent")" "fast refused,standard taken" "the refused request did not go again at standard speed"
sent="$(fm_count)"
submit "$S222" "third"
wait_for 10 "$S222" -F "● Answer 3." || fail "the turn in a pause was never answered"
expect_eq "$(fm_since "$sent")" "standard taken" "a turn in a pause asked for the speed again"

# (d) `/fast` off, then on: the pause is over and the speed is tried again.
fm_run "$S222" "/fast"
fm_off="$(wait_pane 5 "$S222" -F "Speed: standard")" || fail "/fast in a pause did not switch back to standard"
expect_has "$fm_off" -E "$STANDARD_RE" "the footer kept the speed after /fast in a pause"
fm_run "$S222" "/fast"
fm_again="$(wait_pane 5 "$S222" -F "Speed: fast — $TERMS")" || fail "/fast did not come back on after a pause"
expect_has "$fm_again" -E "$FAST_RE" "/fast turned on again is still paused"
sent="$(fm_count)"
submit "$S222" "fourth"
wait_for 10 "$S222" -F "● Answer 4." || fail "the turn after a pause was never answered"
expect_eq "$(fm_since "$sent")" "fast taken" "/fast turned on again did not try the speed again"

# (e) Off while a turn runs. Its first request is held until the switch is
# made; its second, the one with the file it read, goes at standard speed.
sent="$(fm_count)"
touch "$FM_PLAY/hold"
submit "$S222" "read the note"
fm_asked() { [ "$(fm_count)" -gt "$sent" ]; }
poll 10 fm_asked || fail "the held turn never asked"
fm_run "$S222" "/fast"
wait_for 5 "$S222" -F "Speed: standard" || fail "/fast did not switch off while the turn ran"
rm -f "$FM_PLAY/hold"
fm_mid="$(wait_pane 10 "$S222" -F "● Answer 5.")" || fail "the turn /fast was turned off in was never answered"
dump "/fast off in a running turn" "$fm_mid"
expect_eq "$(fm_since "$sent")" "fast taken,standard taken" "/fast off did not reach the running turn's next request"

# (f) An account with no fast mode: answered, and off for good.
fm_run "$S222" "/fast"
wait_for 5 "$S222" -F "Speed: fast — $TERMS" || fail "/fast did not come back on"
expect_file_has "$SMOKE_CFG/config.json" -F '"tier": "fast"' "/fast was not saved with the selection"
sent="$(fm_count)"
echo zero >"$FM_PLAY/refuse"
submit "$S222" "sixth"
wait_for 10 "$S222" -F "● Answer 6." || fail "the turn refused fast mode for good was never answered"
fm_none="$(wait_pane 5 "$S222" -F "Fast mode off: no access to it for claude-opus-5-5 on this account")" || fail "nothing said why fast mode went off"
dump "an account with no fast mode" "$fm_none"
expect_has "$fm_none" -E "$STANDARD_RE" "the footer kept a speed the account does not have"
expect_eq "$(fm_since "$sent")" "fast refused,standard taken" "the refused request did not go again at standard speed"
expect_file_lacks "$SMOKE_CFG/config.json" -F '"tier"' "a speed refused for good is still the saved one"
fm_run "$S222" "/quit"
wait_gone 5 "$S222" || fail "the app did not quit"

# (g) The rollout has every switch (docs/sessions/session-model.md): on, off
# and on, off mid-turn, on, and the refusal's off.
fm_rollout="$(find "$SMOKE_SESSIONS" -name '*.jsonl' | head -1)"
fm_speeds="$(grep -F '"type":"model"' "$fm_rollout" | sed -E -e 's/.*"tier":"([a-z]+)".*/\1/' -e t -e 's/.*/standard/' | paste -sd, -)"
note "the model lines' speeds: $fm_speeds"
expect_eq "$fm_speeds" "fast,standard,fast,standard,fast,standard" "the rollout does not record every switch"

# (h) The same conversation as an older version would have recorded it, and
# nothing saved but it: it comes back on its model, and /fast with it.
fm_old="$SMOKE_TMP/old.jsonl"
sed -E 's/"speed":\{.*\}\}\}$/"speed":{}}}/' "$fm_rollout" >"$fm_old"
expect_eq "$(grep -c '"speed":{}' "$fm_old")" "6" "the fixture for an older rollout is not one"
cp "$fm_old" "$fm_rollout"
rm -f "$SMOKE_CFG/config.json"
launch -c "$FM_DIR" "$S222" 100 40 "$FM_ENV $APP_ABS --continue"
wait_for 10 "$S222" -E "$STANDARD_RE" || fail "--continue did not come back on the conversation's model"
type_text "$S222" "/fast"
fm_resumed="$(wait_pane 5 "$S222" -E "${PALETTE_ROW}fast +$TERMS")" || fail "an older conversation does not offer /fast on resume"
dump "/fast on a resumed conversation" "$fm_resumed"
keys "$S222" Enter
wait_for 5 "$S222" -E "$FAST_RE" || fail "/fast did not come on in the resumed conversation"

# (i) `/model`, on fast: the speed stays behind on a model without it…
# (A switch starts at the picked model's own thinking level, `medium`.)
WITHOUT_RE="$(footer_model_re 'claude-opus-5-6 medium \(anthropic\)')"
fm_run "$S222" "/model"
wait_for 10 "$S222" -F "claude-opus-5-6" || fail "/model did not list the stub's models"
type_text "$S222" "5-6"
wait_for 5 "$S222" -F "(1/1)" || fail "/model did not filter to the one model"
keys "$S222" Enter
wait_for 5 "$S222" -E "$WITHOUT_RE" || fail "the switch did not leave the speed behind"
type_text "$S222" "/fast"
wait_for 5 "$S222" -F "No matching commands" || fail "/fast is offered on a model without fast mode"
keys "$S222" C-u
fm_run "$S222" "/quit"
wait_gone 5 "$S222" || fail "the resumed app did not quit"
# …and comes with one that has it. The list is the one just kept, as an older
# version would have kept it, and the stub sits on the next one, so what is
# picked is a row that names no tier.
FM_LIST="$SMOKE_CFG/model-cache/anthropic.json"
python3 -I - "$FM_LIST" <<'PY' || fail "the kept list named no tier to take away"
import json, sys
with open(sys.argv[1]) as f:
    kept = json.load(f)
kept["app_version"] = "0.1.0"
tiers = [row.pop("service_tiers") for row in kept["models"] if row.get("service_tiers")]
with open(sys.argv[1], "w") as f:
    json.dump(kept, f)
sys.exit(len(tiers) != 1)
PY
touch "$FM_PLAY/hold-list"
launch -c "$FM_DIR" "$S222" 100 40 "$FM_ENV $APP_ABS"
wait_for 10 "$S222" -E "$WITHOUT_RE" || fail "the switched model was not the saved one"
fm_run "$S222" "/model"
wait_for 10 "$S222" -F "refreshing…" || fail "an older version's list was not shown while the new one is out"
type_text "$S222" "5-5"
wait_for 5 "$S222" -F "(1/1)" || fail "/model did not filter to the one model"
keys "$S222" Enter
wait_for 5 "$S222" -E "$(footer_model_re 'claude-opus-5-5 medium \(anthropic\)')" || fail "the switch did not come up at standard speed"
type_text "$S222" "/fast"
fm_picked="$(wait_pane 5 "$S222" -E "${PALETTE_ROW}fast +$TERMS")" || fail "a model picked from an older version's list does not offer /fast"
dump "/fast on a model picked from an older version's list" "$fm_picked"
rm -f "$FM_PLAY/hold-list"
keys "$S222" C-u
fm_run "$S222" "/quit"
wait_gone 5 "$S222" || fail "the app did not quit after the switch"

# (j) Headless: the refusal is stderr's, the answer stdout's.
cat >"$SMOKE_CFG/config.json" <<'JSON'
{ "provider": "anthropic", "model": "claude-opus-5-5",
  "thinking": { "supported": true, "mode": "low", "efforts": ["low", "medium", "high"], "can_disable": false },
  "vision": true, "context": 1000000, "speed": { "tier": "fast" } }
JSON
sent="$(fm_count)"
echo zero >"$FM_PLAY/refuse"
fm_out="$(cd "$FM_DIR" && $FM_ENV $APP_ABS -p "seventh" </dev/null 2>"$SMOKE_TMP/headless.err")"
note "headless: stdout '$fm_out', stderr '$(cat "$SMOKE_TMP/headless.err")'"
expect_eq "$fm_out" "Answer 7." "the headless run was not answered on stdout"
expect_file_has "$SMOKE_TMP/headless.err" -F "Fast mode off: no access to it for claude-opus-5-5 on this account" "the headless run did not say why fast mode went off"
expect_eq "$(fm_since "$sent")" "fast refused,standard taken" "the headless request did not go again at standard speed"
