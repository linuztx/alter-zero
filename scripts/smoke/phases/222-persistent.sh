#!/usr/bin/env bash
# Phase 222 — /persistent: offered by the model's record, a message mid-turn, a sleep typing ends, and what a resume keeps

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Persistent mode (docs/llm/persistent-mode.md) is a level of a ChatGPT
# model's record that is a mode of its own here. A local stub stands in for
# the token mint, the catalog and the Responses API, and the phase reads both
# ends: the screen, and the requests the stub was sent.

S222="${S}_persistent"

# ---- a model that lists no such level has no such command ----
launch "$S222" 80 24
type_text "$S222" "/persistent"
none="$(wait_pane 5 "$S222" -F "No matching commands")"
dump "the demo's palette on /persistent" "$none"
expect_has "$none" -F "No matching commands" "the demo offered /persistent"
tmux kill-session -t "$S222" 2>/dev/null

# ---- one whose record lists it ----
P_LOG="$SMOKE_TMP/persistent.log"
P_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
python3 - "$P_PORT" "$P_LOG" <<'PY' &
import base64, json, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

port, log = int(sys.argv[1]), sys.argv[2]

def b64url(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()

claims = {
    "https://api.openai.com/auth": {"chatgpt_account_id": "acct-222", "chatgpt_plan_type": "pro"},
    "exp": 4102444800,
}
jwt = ".".join([b64url(b'{"alg":"none"}'), b64url(json.dumps(claims).encode()), b64url(b"sig")])

catalog = {"models": [{
    "slug": "gpt-6.3-astra",
    "display_name": "GPT-6.3 Astra",
    "default_reasoning_level": "medium",
    "supported_reasoning_levels": [
        {"effort": "low", "description": "Fast responses with lighter reasoning"},
        {"effort": "medium", "description": "Balances speed and reasoning depth"},
        {"effort": "persistent", "description": "Keep working on long-running tasks"},
    ],
    "model_messages": {
        "persistent_instructions": "Keep going until it is done. Wait with clock.sleep.",
        "persistent_turn_budget": {
            "instructions": "You have a day.",
            "deadline_template": "The task deadline is {{ deadline }}.",
            "budget_seconds": 86400,
            "refresh_interval_seconds": 43200,
        },
    },
}]}

def call(id, name, arguments):
    return {"type": "function_call", "id": "fc_" + id, "call_id": "call_" + id,
            "name": name, "arguments": json.dumps(arguments), "status": "completed"}

def said(text):
    return {"type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
            "content": [{"type": "output_text", "text": text, "annotations": []}]}

def stream(items):
    events = [{"type": "response.created", "response": {"id": "resp_222", "status": "in_progress"}}]
    for i, item in enumerate(items):
        if item["type"] == "message":
            events.append({"type": "response.output_text.delta", "output_index": i,
                           "delta": item["content"][0]["text"]})
        else:
            events.append({"type": "response.output_item.added", "output_index": i,
                           "item": dict(item, arguments="")})
        events.append({"type": "response.output_item.done", "output_index": i, "item": item})
    events.append({"type": "response.completed", "response": {
        "id": "resp_222", "status": "completed", "output": items,
        "usage": {"input_tokens": 1200, "output_tokens": 6, "total_tokens": 1206}}})
    return "".join("event: %s\ndata: %s\n\n" % (e["type"], json.dumps(e)) for e in events).encode()

class Stub(BaseHTTPRequestHandler):
    rounds = 0

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)).decode()
                          if self.path != "/oauth/token" else "null")
        if self.path == "/oauth/token":
            return self.reply(200, "application/json", json.dumps(
                {"access_token": jwt, "refresh_token": "rt-222"}).encode())
        if self.path != "/responses":
            return self.reply(404, "application/json", b"{}")
        with open(log, "a") as f:
            f.write(json.dumps(body) + "\n")
        if not any(tool.get("name") == "bash" for tool in body.get("tools") or []):
            return self.reply(200, "text/event-stream", stream([said("Aside")]))
        Stub.rounds += 1
        items = {
            1: [call("1", "send_message_to_user_async", {"message": "The **first** result is in."}),
                call("2", "sleep", {"duration_ms": 43200000})],
            2: [said("All done now.")],
        }.get(Stub.rounds, [said("Back to normal.")])
        self.reply(200, "text/event-stream", stream(items))

    def do_GET(self):
        known = self.path.startswith("/models")
        self.reply(200 if known else 404, "application/json", json.dumps(catalog if known else {}).encode())

    def reply(self, status, kind, data):
        self.send_response(status)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_args):
        pass

HTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
P_SERVER=$!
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
TOML
P_DIR="$(work_dir)"
# A selection saved for the directory, with nothing known of the model: the
# startup probe learns it, and config.json is where that lands.
printf '{"provider":"chatgpt_codex","model":"gpt-6.3-astra"}\n' >"$SMOKE_CFG/config.json"
P_RUN="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_OPENAI_ISSUER=$P_BASE ALTER_ZERO_PROVIDERS_FILE=$P_PROVIDERS CHATGPT_CODEX_REFRESH_TOKEN=rt-222 $APP_ABS"
AT_LEVEL="$(footer_model_re 'gpt-6\.3-astra medium \(chatgpt-codex\)')"
IN_MODE="$(footer_model_re 'gpt-6\.3-astra persistent \(chatgpt-codex\)')"
launch -c "$P_DIR" "$S222" 100 40 "$P_RUN"
learned="$(wait_pane 10 "$S222" -E "$AT_LEVEL")"
expect_has "$learned" -E "$AT_LEVEL" "the probe never learned the model's levels"

type_text "$S222" "/persistent"
row="$(wait_pane 5 "$S222" -E "${PALETTE_ROW}persistent +Keep working on long-running tasks")"
dump "the palette on /persistent" "$row"
expect_has "$row" -E "${PALETTE_ROW}persistent +Keep working on long-running tasks" "/persistent is not a row wearing the record's description"
keys "$S222" Enter
on="$(wait_pane 5 "$S222" -F "Persistent mode: on — Keep working on long-running tasks")"
dump "/persistent on" "$on"
expect_has "$on" -F "Persistent mode: on — Keep working on long-running tasks" "the mode was not confirmed"
expect_has "$on" -E "$IN_MODE" "the footer does not name the mode in the level's place"

# The turn: a message that reads as the agent's words, with the turn going on
# behind it, asleep for twelve hours.
submit "$S222" "watch the build"
asleep="$(wait_pane 10 "$S222" -F "Sleep(12h)")"
dump "a message sent, and the turn asleep" "$asleep"
expect_has "$asleep" -F "Sleep(12h)" "the sleep's cell does not say how long"
expect_has "$asleep" -E "^● The first result is in\.$" "the message is not drawn as a reply"
expect_lacks "$asleep" -F "SendMessage" "the message wears the call that carried it"
expect_has "$asleep" -F "esc to interrupt" "the message ended the turn"
expect_lacks "$asleep" -F "Keep going until it is done" "the mode's instructions are on screen"

# Typing ends the sleep, and the round after it reads what was typed.
submit "$S222" "any news?"
woken="$(wait_pane 10 "$S222" -F "All done now.")"
dump "woken by a message" "$woken"
expect_has "$woken" -F "All done now." "typing did not end the sleep"
expect_has "$woken" -F "any news?" "the message that woke it is not in the conversation"

# Off again: the footer goes back to the level, and the model is told.
wait_settled 10 "$S222" -E "^❯" >/dev/null
submit "$S222" "/persistent"
off="$(wait_pane 5 "$S222" -F "Persistent mode: off")"
expect_has "$off" -E "$AT_LEVEL" "the footer did not go back to the level under the mode"
submit "$S222" "thanks"
normal="$(wait_pane 10 "$S222" -F "Back to normal.")"
expect_has "$normal" -F "Back to normal." "the turn after the mode did not run"

# What went over the wire.
checked="$(python3 - "$P_LOG" <<'PY'
import json, sys
turns = [json.loads(line) for line in open(sys.argv[1])]
turns = [t for t in turns if any(tool.get("name") == "bash" for tool in t.get("tools") or [])]
assert len(turns) == 3, "%d requests" % len(turns)
effort = [t["reasoning"]["effort"] for t in turns]
assert effort == ["disabled", "disabled", "medium"], effort
names = [{tool.get("name") for tool in t["tools"]} for t in turns]
ours = {"send_message_to_user_async", "sleep", "current_time"}
assert ours <= names[0] and not ours & names[2], names
def texts(turn):
    return [part.get("text", "") for item in turn["input"] if item.get("type", "message") == "message"
            for part in item["content"]]
first = "\n".join(texts(turns[0]))
assert "Wait with sleep." in first, "the record's name for the tool was sent"
assert "The task deadline is 2" in first, first
assert first.rstrip().endswith("watch the build"), "the message is not the last thing read"
second = json.dumps(turns[1]["input"])
assert '\\"accepted\\":true' in second and "any news?" in second, second[-600:]
last = "\n".join(texts(turns[2]))
assert "no longer apply" in last and last.rstrip().endswith("thanks"), last[-600:]
print("wire ok")
PY
)"
dump "the requests" "$checked"
expect_has "$checked" -F "wire ok" "a request was not what the mode sends"

# ---- it is the session's: a resume brings it back, a new session starts without ----
wait_settled 10 "$S222" -E "^❯" >/dev/null
submit "$S222" "/persistent"
wait_for 5 "$S222" -E "$IN_MODE" || fail "the mode did not come back on"
tmux kill-session -t "$S222" 2>/dev/null
expect_file_has "$SMOKE_CFG/config.json" -F "Keep working on long-running tasks" "the offer was not remembered for the directory"
expect_file_lacks "$SMOKE_CFG/config.json" -E '"on": *true' "config.json remembers the mode as on"
launch -c "$P_DIR" "$S222" 100 40 "$P_RUN"
fresh="$(wait_pane 5 "$S222" -E "$AT_LEVEL")"
expect_has "$fresh" -E "$AT_LEVEL" "a new session opened in persistent mode"
tmux kill-session -t "$S222" 2>/dev/null
launch -c "$P_DIR" "$S222" 100 40 "$P_RUN --continue"
resumed="$(wait_pane 10 "$S222" -E "$IN_MODE")"
dump "the conversation resumed" "$resumed"
expect_has "$resumed" -E "$IN_MODE" "the resumed conversation lost the mode"
expect_has "$resumed" -E "^● The first result is in\.$" "the resumed message is not drawn as a reply"
expect_lacks "$resumed" -F "Persistent deadline" "a note of the mode's is on screen"
# …and /clear ends it with the conversation.
submit "$S222" "/clear"
cleared="$(wait_pane 5 "$S222" -E "$AT_LEVEL")"
expect_has "$cleared" -E "$AT_LEVEL" "/clear left the mode on"

kill "$P_SERVER" 2>/dev/null
tmux kill-session -t "$S222" 2>/dev/null
