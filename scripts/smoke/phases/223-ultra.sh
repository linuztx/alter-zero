#!/usr/bin/env bash
# Phase 223 — ultra: the level a ChatGPT request carries for it, the word to delegate, and that it ends with the conversation

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Codex's ultra (docs/llm/ultra.md) is a level on screen and an instruction on
# the wire. A stub stands in for the ChatGPT backend, as in phase 222, and the
# phase reads the screen, config.json and the requests.

S223="${S}_ultra"
U_LOG="$SMOKE_TMP/ultra.log"
U_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
python3 - "$U_PORT" "$U_LOG" <<'PY' &
import base64, json, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

port, log = int(sys.argv[1]), sys.argv[2]

def b64url(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()

claims = {
    "https://api.openai.com/auth": {"chatgpt_account_id": "acct-223", "chatgpt_plan_type": "pro"},
    "exp": 4102444800,
}
jwt = ".".join([b64url(b'{"alg":"none"}'), b64url(json.dumps(claims).encode()), b64url(b"sig")])
levels = [("medium", "Balances speed and reasoning depth"), ("xhigh", "Extra high reasoning"),
          ("max", "Maximum reasoning"), ("ultra", "Automatic task delegation")]
catalog = {"models": [{
    "slug": "gpt-6-astra",
    "display_name": "GPT-6 Astra",
    "default_reasoning_level": "medium",
    "multi_agent_reasoning_effort": "xhigh",
    "supported_reasoning_levels": [{"effort": e, "description": d} for e, d in levels],
}]}

def stream(text):
    item = {"type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
            "content": [{"type": "output_text", "text": text, "annotations": []}]}
    events = [
        {"type": "response.created", "response": {"id": "resp_223", "status": "in_progress"}},
        {"type": "response.output_text.delta", "output_index": 0, "delta": text},
        {"type": "response.output_item.done", "output_index": 0, "item": item},
        {"type": "response.completed", "response": {
            "id": "resp_223", "status": "completed", "output": [item],
            "usage": {"input_tokens": 1200, "output_tokens": 6, "total_tokens": 1206}}},
    ]
    return "".join("event: %s\ndata: %s\n\n" % (e["type"], json.dumps(e)) for e in events).encode()

class Stub(BaseHTTPRequestHandler):
    rounds = 0

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("content-length") or 0)).decode()
        if self.path == "/oauth/token":
            return self.reply(200, "application/json", json.dumps(
                {"access_token": jwt, "refresh_token": "rt-223"}).encode())
        if self.path != "/responses":
            return self.reply(404, "application/json", b"{}")
        body = json.loads(raw)
        with open(log, "a") as f:
            f.write(json.dumps(body) + "\n")
        if not any(tool.get("name") == "bash" for tool in body.get("tools") or []):
            return self.reply(200, "text/event-stream", stream("Aside"))
        Stub.rounds += 1
        self.reply(200, "text/event-stream", stream("Reply number %d." % Stub.rounds))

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
U_SERVER=$!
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
U_DIR="$(work_dir)"
# As an older build left it: saved at ultra, with nothing kept of what the
# level runs at. No conversation starts there, and the probe learns the rest.
printf '%s\n' '{"provider":"chatgpt_codex","model":"gpt-6-astra","vision":true,"speed":{},"persistent":{},"thinking":{"supported":true,"mode":"ultra","efforts":["medium","xhigh","max","ultra"],"can_disable":true,"default_effort":"medium","descriptions":{}}}' >"$SMOKE_CFG/config.json"
U_RUN="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_OPENAI_ISSUER=$U_BASE ALTER_ZERO_PROVIDERS_FILE=$U_PROVIDERS CHATGPT_CODEX_REFRESH_TOKEN=rt-223 $APP_ABS"
AT_MEDIUM="$(footer_model_re 'gpt-6-astra medium \(chatgpt-codex\)')"
AT_MAX="$(footer_model_re 'gpt-6-astra max \(chatgpt-codex\)')"
AT_ULTRA="$(footer_model_re 'gpt-6-astra ultra \(chatgpt-codex\)')"
launch -c "$U_DIR" "$S223" 100 40 "$U_RUN"
opened="$(wait_pane 10 "$S223" -E "$AT_MEDIUM")"
dump "a directory an older build left at ultra" "$opened"
expect_has "$opened" -E "$AT_MEDIUM" "a new conversation started at ultra"
for _ in $(seq 1 100); do # the probe's answer reaches the file
	grep -qE '"ultra_effort": *"xhigh"' "$SMOKE_CFG/config.json" && break
	sleep 0.1
done
expect_file_has "$SMOKE_CFG/config.json" -E '"ultra_effort": *"xhigh"' "the probe never learned what ultra runs at"

# Ctrl+T passes it by: medium, xhigh, max, then off again.
keys "$S223" C-t
keys "$S223" C-t
wait_for 5 "$S223" -E "$AT_MAX" || fail "Ctrl+T did not reach max"
submit "$S223" "at max"
wait_for 10 "$S223" -F "Reply number 1." || fail "the turn at max did not run"
wait_settled 10 "$S223" -E "^❯" >/dev/null

# /effort offers it, and the toast says what it costs.
submit "$S223" "/effort"
wait_for 5 "$S223" -F "ultra" || fail "/effort does not list ultra"
keys "$S223" End
keys "$S223" Enter
chosen="$(wait_pane 5 "$S223" -E "$AT_ULTRA")"
dump "ultra chosen" "$chosen"
expect_has "$chosen" -F "Thinking: ultra — Automatic task delegation · highest usage" "the choice was not confirmed"
expect_has "$chosen" -E "$AT_ULTRA" "the footer does not name the level"
submit "$S223" "a big job"
wait_for 10 "$S223" -F "Reply number 2." || fail "the turn at ultra did not run"
wait_settled 10 "$S223" -E "^❯" >/dev/null
submit "$S223" "the rest of it"
told="$(wait_pane 10 "$S223" -F "Reply number 3.")"
expect_lacks "$told" -F "multi-agent delegation" "the instruction is on screen"
expect_file_lacks "$SMOKE_CFG/config.json" -E '"mode": *"ultra"' "config.json keeps ultra as the default"
expect_file_has "$SMOKE_CFG/config.json" -E '"mode": *"max"' "the level under it was not kept as the default"
tmux kill-session -t "$S223" 2>/dev/null

# The conversation keeps it, a new one does not, and /clear ends it.
launch -c "$U_DIR" "$S223" 100 40 "$U_RUN"
fresh="$(wait_pane 5 "$S223" -E "$AT_MAX")"
expect_has "$fresh" -E "$AT_MAX" "a new session did not start at the level under ultra"
tmux kill-session -t "$S223" 2>/dev/null
launch -c "$U_DIR" "$S223" 100 40 "$U_RUN --continue"
resumed="$(wait_pane 10 "$S223" -E "$AT_ULTRA")"
dump "the conversation resumed" "$resumed"
expect_has "$resumed" -E "$AT_ULTRA" "the resumed conversation lost the level"
submit "$S223" "resumed"
wait_for 10 "$S223" -F "Reply number 4." || fail "the resumed turn did not run"
wait_settled 10 "$S223" -E "^❯" >/dev/null
submit "$S223" "/clear"
cleared="$(wait_pane 5 "$S223" -E "$AT_MAX")"
expect_has "$cleared" -E "$AT_MAX" "/clear left the session at ultra"
submit "$S223" "a new subject"
wait_for 10 "$S223" -F "Reply number 5." || fail "the turn after /clear did not run"

checked="$(python3 - "$U_LOG" <<'PY'
import json, sys
turns = [json.loads(line) for line in open(sys.argv[1])]
turns = [t for t in turns if any(tool.get("name") == "bash" for tool in t.get("tools") or [])]
effort = [t["reasoning"]["effort"] for t in turns]
assert effort == ["max", "xhigh", "xhigh", "xhigh", "max"], effort
def text(turn):
    return "\n".join(part.get("text", "") for item in turn["input"] if item.get("type", "message") == "message"
                     for part in item["content"])
told = [text(t).count("Proactive multi-agent delegation is active.") for t in turns]
assert told == [0, 1, 1, 1, 0], told
assert text(turns[1]).rstrip().endswith("a big job"), "the message is not the last thing read"
assert all(any(tool.get("name") == "agent" for tool in t["tools"]) for t in turns), "no agent tool"
print("wire ok")
PY
)"
dump "the requests" "$checked"
expect_has "$checked" -F "wire ok" "a request was not what the level sends"

kill "$U_SERVER" 2>/dev/null
tmux kill-session -t "$S223" 2>/dev/null
