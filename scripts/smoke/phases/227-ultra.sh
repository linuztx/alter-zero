#!/usr/bin/env bash
# Phase 227 — ultra: chosen on the /effort page alone, the level and the instruction its requests carry, a subagent it launches, and that it goes with its conversation

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# A ChatGPT model's `ultra` (docs/llm/ultra.md) is a way of working: a request
# asks for the level the model's record names for it, and the conversation is
# told to hand work to subagents. The ChatGPT backend is a local stub, as in
# phase 222: the token mint, the `/models` catalog and the Responses stream.
# The session starts on a config.json an older build left at `ultra`, which no
# new conversation starts at, so it must open at the model's default and learn
# from the listing what `ultra` is asked for at. Ctrl+T must pass the level by.
# The /effort page chooses it, naming its cost, and the turn after that must ask
# for the record's level with the instruction ahead of its message; the
# subagent the stub's model then launches must run at that level and hear
# nothing of delegating. The level is its conversation's own: config.json keeps
# the one under it, where /clear and a new session start, and each conversation
# left at `ultra` comes back at it, `--continue` included. Leaving it tells the
# model so, once.

S227="${S}_ultra"
U_DIR="$(work_dir)"
U_LOG="$SMOKE_TMP/ultra.log"
U_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
python3 - "$U_PORT" "$U_LOG" <<'PY' &
import base64, json, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

port, log = int(sys.argv[1]), sys.argv[2]

def b64url(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()

# An access token whose claims name the seat; the app never verifies the
# signature (docs/providers/chatgpt.md), only reads the payload.
claims = {
    "https://api.openai.com/auth": {"chatgpt_account_id": "acct-227", "chatgpt_plan_type": "pro"},
    "exp": 4102444800,
}
jwt = ".".join([b64url(b'{"alg":"none"}'), b64url(json.dumps(claims).encode()), b64url(b"sig")])

LEVELS = [("medium", "Everyday tasks"), ("xhigh", "Hard problems"), ("max", "The hardest"),
          ("ultra", "Automatic task delegation")]
CATALOG = {"models": [{
    "slug": "gpt-stub", "display_name": "GPT Stub", "context_window": 272000,
    "input_modalities": ["text", "image"], "default_reasoning_level": "medium",
    "multi_agent_reasoning_effort": "xhigh",
    "supported_reasoning_levels": [{"effort": e, "description": d} for e, d in LEVELS],
}]}

def text(words):
    return [{"type": "response.output_text.delta", "delta": words}]

def launch(number):
    call = {"type": "function_call", "id": f"fc_{number}", "call_id": f"call_{number}", "name": "agent",
            "arguments": json.dumps({"description": "Audit the parser", "prompt": "Audit the parser module.",
                                     "run_in_background": False})}
    return [{"type": "response.output_item.added", "output_index": 1, "item": dict(call, arguments="")},
            {"type": "response.output_item.done", "output_index": 1, "item": call}]

def said(body):
    return "\n\n".join(part.get("text", "") for item in body["input"] if item.get("role") == "user"
                       for part in item["content"])

def answer(body):
    """By what the request ends on: the subagent's prompt, its report, or one of
    the phase's messages, which the reply repeats."""
    last = body["input"][-1]
    if last.get("type") == "function_call_output":
        return text("The parser is sound.")
    words = said(body)
    if words.endswith("Audit the parser module."):
        return text("Nothing wrong in the parser.")
    if words.endswith("audit the modules"):
        return launch(1)
    return text("Answer to: " + words.rsplit("\n", 1)[-1])

USAGE = {"input_tokens": 12000, "output_tokens": 5, "total_tokens": 12005}

class Stub(BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length") or 0)).decode()
        if self.path == "/oauth/token":
            self.reply("application/json", json.dumps({"access_token": jwt, "refresh_token": "rt-227"}))
        elif self.path.startswith("/responses"):
            with open(log, "a") as f:
                f.write(json.dumps(json.loads(body)) + "\n")
            done = {"type": "response.completed", "response": {"status": "completed", "usage": USAGE}}
            frames = answer(json.loads(body)) + [done]
            self.reply("text/event-stream", "".join(f"data: {json.dumps(frame)}\n\n" for frame in frames))
        else:
            self.reply("application/json", "{}", 404)

    def do_GET(self):
        listed = self.path.startswith("/models")
        self.reply("application/json", json.dumps(CATALOG if listed else {}), 200 if listed else 404)

    def reply(self, kind, words, status=200):
        data = words.encode()
        self.send_response(status)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_args):
        pass

ThreadingHTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
U_SERVER=$!
smoke_on_exit kill "$U_SERVER"
for _ in $(seq 1 30); do # wait for the stub to listen
	if python3 -c "import socket, sys; s = socket.socket(); s.settimeout(0.2); sys.exit(0 if s.connect_ex(('127.0.0.1', $U_PORT)) == 0 else 1)" 2>/dev/null; then
		break
	fi
	sleep 0.1
done
U_BASE="http://127.0.0.1:$U_PORT"
U_PROVIDERS="$SMOKE_TMP/providers.toml"
cat >"$U_PROVIDERS" <<TOML
[providers.chatgpt_codex]
name = "ChatGPT Codex"
auth = "chatgpt_codex"
wire_api = "responses"
description = "Sign in with your ChatGPT Plus/Pro account"
api_key_env = "CHATGPT_CODEX_REFRESH_TOKEN"

[providers.chatgpt_codex.kwargs]
api_base = "$U_BASE"
TOML
# What an older build left behind: `ultra` kept like any other level, and
# nothing about what the record has it asked for at.
U_SETTINGS="$SMOKE_CFG/config.json"
cat >"$U_SETTINGS" <<'JSON'
{
  "provider": "chatgpt_codex",
  "model": "gpt-stub",
  "thinking": {"supported": true, "mode": "ultra", "efforts": ["medium", "xhigh", "max", "ultra"], "can_disable": true, "default_effort": "medium", "descriptions": {}},
  "vision": true,
  "context": 272000,
  "speed": {}
}
JSON
U_APP="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_OPENAI_ISSUER=$U_BASE ALTER_ZERO_PROVIDERS_FILE=$U_PROVIDERS CHATGPT_CODEX_REFRESH_TOKEN=rt-227 $APP_ABS"
at() { footer_model_re "gpt-stub $1 \\(chatgpt-codex\\)"; } # at LEVEL — the footer at it
kept() { poll 5 grep -q "\"mode\": \"$1\"" "$U_SETTINGS"; }  # kept LEVEL — as the directory's
# answered MESSAGE N — send it and wait for the answer that ends the Nth turn
# of this screen.
answered() {
	submit "$S227" "$1"
	wait_for 15 "$S227" -F "Answer to: $1" || fail "\"$1\" was never answered"
	wait_summaries 10 "$S227" "$2" || fail "the turn on \"$1\" did not end"
}
choose_ultra() {
	submit "$S227" "/effort"
	wait_for 8 "$S227" -F "to confirm" || fail "/effort did not open"
	keys "$S227" End
	page="$(wait_pane 5 "$S227" -F "Automatic task delegation")"
	keys "$S227" Enter
	wait_for 8 "$S227" -E "$(at ultra)" || fail "the /effort page did not choose ultra"
}

# No new conversation starts at it, and the listing says the rest.
launch -c "$U_DIR" "$S227" 100 40 "$U_APP"
opened="$(wait_pane 8 "$S227" -E "$(at medium)")"
dump "a file an older build left at ultra" "$opened"
expect_has "$opened" -E "$(at medium)" "a new conversation did not start at the model's default"
poll 10 grep -q '"ultra_effort": "xhigh"' "$U_SETTINGS" ||
	fail "the launch never learned from the listing what ultra is asked for at"

# Ctrl+T goes from the last level under it to the first, and the choice is kept.
keys "$S227" C-t
wait_for 5 "$S227" -E "$(at xhigh)" || fail "Ctrl+T did not reach xhigh"
keys "$S227" C-t
wait_for 5 "$S227" -E "$(at max)" || fail "Ctrl+T did not reach max"
keys "$S227" C-t
wait_for 5 "$S227" -E "$(at off)" || fail "Ctrl+T went on to ultra"
for _ in 1 2 3; do keys "$S227" C-t; done
wait_for 5 "$S227" -E "$(at max)" || fail "Ctrl+T did not come round to max"
answered "a question at max" 1

# The page offers it with what it costs, and so does the toast.
choose_ultra
dump "the /effort page on ultra" "$page"
expect_has "$page" -F "Automatic task delegation · highest usage" "the page does not say what the level does and costs"
chosen="$(wait_pane 5 "$S227" -F "Thinking: ultra")"
dump "ultra chosen" "$chosen"
expect_has "$chosen" -F "Thinking: ultra — Automatic task delegation · highest usage" "the toast does not say what the level does and costs"

# Its turn launches a subagent, and the model alone reads why.
submit "$S227" "audit the modules"
audited="$(wait_pane 20 "$S227" -F "The parser is sound.")"
dump "a turn at ultra" "$audited"
expect_has "$audited" -F "Audit the parser" "the subagent has no cell"
expect_lacks "$audited" -F "multi-agent delegation" "the instruction is on screen"
wait_summaries 10 "$S227" 2 || fail "the turn at ultra did not end"
keys "$S227" C-o
wait_for 8 "$S227" -F "T R A N S C R I P T" || fail "Ctrl+O did not open the transcript"
note="$(wait_pane 5 "$S227" -F "● Automatic delegation on")"
dump "what the model was told, in the transcript" "$note"
expect_has "$note" -F "Proactive multi-agent delegation is active." "the transcript does not have what the model was told"
keys "$S227" q
wait_for 8 "$S227" -E "$(at ultra)" || fail "the transcript did not close"
answered "anything else?" 3
expect_file_has "$U_SETTINGS" -F '"mode": "max"' "config.json does not keep the level under ultra"
expect_file_lacks "$U_SETTINGS" -F '"mode": "ultra"' "config.json keeps ultra, so every new session would start at it"

# A new conversation starts under it, and can be put at it as well; the one put
# away comes back at it, also from another that is at it already.
submit "$S227" "/clear"
cleared="$(wait_pane 8 "$S227" -E "$(at max)")"
dump "after /clear" "$cleared"
expect_has "$cleared" -E "$(at max)" "/clear kept ultra for the new conversation"
answered "a new subject" 1
choose_ultra
answered "at ultra as well" 2
submit "$S227" "/resume"
wait_for 10 "$S227" -F "Resume a previous session" || fail "/resume did not open the picker"
type_text "$S227" "a question at max"
wait_for 5 "$S227" -F "a question at max" || fail "the picker does not find the first conversation"
keys "$S227" Enter
back="$(wait_pane 10 "$S227" -F "The parser is sound.")"
dump "the first conversation, taken up from another at ultra" "$back"
wait_for 5 "$S227" -E "$(at ultra)" || fail "a conversation left at ultra did not come back at it"
answered "where were we?" 4

# Out of it: the model is told once.
keys "$S227" C-t
wait_for 5 "$S227" -E "$(at off)" || fail "Ctrl+T did not leave ultra"
for _ in 1 2; do keys "$S227" C-t; done
wait_for 5 "$S227" -E "$(at xhigh)" || fail "Ctrl+T did not reach the level ultra asks for"
answered "thanks" 5
kept xhigh || fail "config.json does not keep the level chosen after ultra"
tmux kill-session -t "$S227" 2>/dev/null

# The newest conversation here is the first one, now at xhigh; the second is
# taken up at ultra by its own launch, and a plain one starts under it.
launch -c "$U_DIR" "$S227" 100 40 "$U_APP"
fresh="$(wait_pane 8 "$S227" -E "$(at xhigh)")"
expect_has "$fresh" -E "$(at xhigh)" "a new session did not start at the level the directory keeps"
choose_ultra
answered "one more job" 1
tmux kill-session -t "$S227" 2>/dev/null
launch -c "$U_DIR" "$S227" 100 40 "$U_APP --continue"
resumed="$(wait_pane 10 "$S227" -E "$(at ultra)")"
dump "a conversation continued at ultra" "$resumed"
expect_has "$resumed" -E "$(at ultra)" "--continue did not bring the level back"
answered "go on" 2
kept xhigh || fail "continuing at ultra changed what a new session starts at"
tmux kill-session -t "$S227" 2>/dev/null

# ---- the wire ----
python3 - "$U_LOG" <<'PY' || fail "the requests were not what ultra sends"
import json, sys
sent = [json.loads(line) for line in open(sys.argv[1])]
ON, OFF = "Proactive multi-agent delegation is active.", "Proactive multi-agent delegation is off"
OPENS, CLOSES = '<alter_zero_internal_context source="multi_agent_mode">', "</alter_zero_internal_context>"

def said(body):
    return "\n\n".join(part.get("text", "") for item in body["input"] if item.get("role") == "user"
                       for part in item["content"])

def tools(body):
    return [tool.get("name") for tool in body.get("tools", [])]

# The lead is offered the tool that launches agents; the subagent is not, and
# neither is a request that is no turn (a recap, a title).
turns = [body for body in sent if "agent" in tools(body)]
agents = [body for body in sent if said(body).endswith("Audit the parser module.")]
ends = ["a question at max", "audit the modules", "audit the modules", "anything else?", "a new subject",
        "at ultra as well", "where were we?", "thanks", "one more job", "go on"]
assert [said(body).rsplit("\n", 1)[-1] for body in turns] == ends, [said(b)[-60:] for b in turns]
asked = [body["reasoning"]["effort"] for body in turns]
assert asked == ["max", "xhigh", "xhigh", "xhigh", "max", "xhigh", "xhigh", "xhigh", "xhigh", "xhigh"], asked

# Told once where the level is chosen, right ahead of the message that opens the
# turn, and once that it is off.
told = [(said(body).count(ON), said(body).count(OFF)) for body in turns]
assert told == [(0, 0), (1, 0), (1, 0), (1, 0), (0, 0), (1, 0), (1, 0), (1, 1), (1, 0), (1, 0)], told
for number, message in ((1, "audit the modules"), (5, "at ultra as well"), (7, "thanks"), (8, "one more job")):
    words = said(turns[number])
    assert words.endswith(f"{CLOSES}\n\n{message}"), words[-200:]
assert "`agent` tool" in said(turns[1]), said(turns[1])
for before, after in ((1, 2), (2, 3), (3, 6), (6, 7), (8, 9)):
    was = turns[before]["input"]
    assert turns[after]["input"][:len(was)] == was, f"the prefix moved between {before} and {after}"

# The subagent runs at the level `ultra` asks for, and hears nothing of it.
assert len(agents) == 1, f"{len(agents)} subagent requests"
assert agents[0]["reasoning"]["effort"] == "xhigh", agents[0]["reasoning"]
assert OPENS not in said(agents[0]) and "agent" not in tools(agents[0]), said(agents[0])
print("ok: the level, the instruction and the subagent of ultra")
PY
