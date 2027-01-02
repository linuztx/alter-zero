#!/usr/bin/env bash
# Phase 225 — llama.cpp: one server over one model, one behind a key, and a router

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# llama.cpp as a local server (docs/providers/llama-cpp.md), its own half of
# what Phase 141 walks for LM Studio and Ollama. Local stubs answer with what
# a real llama-server sent, trimmed. Against the real binary:
#   (a) the list of local servers offers it, unconfigured, and its page opens
#       on its own address, naming the port older builds listen on;
#   (b) a server still loading its model is said to be, not mistaken for
#       something else, and nothing is saved;
#   (c) a server running one model passes: LLAMACPP_HOST is saved, and /model
#       lists the model by its file's name, never the path it was loaded from;
#   (d) its chat template has a thinking switch: Ctrl+T's Off rides the next
#       request as `reasoning_effort: "none"`, and On sends nothing;
#   (e) an older build lists its models to anyone and refuses the chat: the
#       test still asks for the key, and saves LLAMACPP_API_KEY;
#   (f) a router lists the models that can chat. One it has not loaded is
#       asked nothing, so reading the list loads none; once a turn has had it
#       loaded, the gauge takes the window it really runs with and Ctrl+T the
#       levels its template takes, with no trip through /model;
#   (g) a prompt longer than the window ends the turn on the `--ctx-size` to
#       restart the server with.
S225="${S}_llamacpp"
C_LOG="$SMOKE_TMP/llamacpp.log"
c_port() {
	python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'
}
C_LOADING="$(c_port)"
C_ONE="$(c_port)"
C_KEY="$(c_port)"
C_ROUTER="$(c_port)"
C_FULL="$(c_port)"

# c_stub MODE PORT — one stub llama-server in the background, killed at exit.
# It logs each request, a chat's with the `reasoning_effort` it carried.
c_stub() {
	python3 - "$1" "$2" "$C_LOG" <<'PY' &
import json, sys
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs, urlsplit

mode, port, log = sys.argv[1], int(sys.argv[2]), sys.argv[3]
KEY = "Bearer sk-llama-smoke"
TEXT = {"input_modalities": ["text"], "output_modalities": ["text"]}
ROUTED = "ggml-org/gemma-4-E4B-it-GGUF:Q4_K_M"
loaded = False

def record(name, **facts):
    return {"id": name, "object": "model", "owned_by": "llamacpp", "created": 1, **facts}

def listing():
    if mode != "router":
        return [record("/home/me/models/Qwen3.5-2B-Q4_K_M.gguf", aliases=[], architecture=TEXT,
                       meta={"n_ctx": 32768, "n_ctx_train": 262144})]
    here = {"status": {"value": "loaded"}, "meta": {"n_ctx": 40960, "n_ctx_train": 131072}}
    return [
        record(ROUTED, architecture=TEXT, context_length=131072,
               **(here if loaded else {"status": {"value": "unloaded"}})),
        record("still-downloading", status={"value": "downloading"}),
        record("a-voice", status={"value": "unloaded"}, context_length=8192,
               architecture={"input_modalities": ["text"], "output_modalities": ["audio"]}),
    ]

def props():
    if mode == "router":
        return {"default_generation_settings": {"n_ctx": 40960}, "chat_template": "{{ reasoning_effort }}",
                "chat_template_caps": {"supports_reasoning_effort": True,
                                       "reasoning_effort_levels": ["low", "medium", "high"]}}
    return {"default_generation_settings": {"n_ctx": 32768},
            "chat_template": "{%- if enable_thinking is defined %}",
            "chat_template_caps": {"supports_reasoning_effort": False, "reasoning_effort_levels": []}}

class Stub(BaseHTTPRequestHandler):
    def reply(self, status, body, kind="application/json"):
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        self.send_response(status)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def refuse(self, status, message, kind, **more):
        self.reply(status, {"error": {"code": status, "message": message, "type": kind, **more}})

    def note(self, extra=""):
        with open(log, "a") as f:
            f.write(f"{mode} {self.command} {self.path}{extra}\n")

    def keyless(self):
        return mode == "key" and self.headers.get("authorization") != KEY

    def do_GET(self):
        self.note()
        url = urlsplit(self.path)
        if mode == "loading":
            return self.refuse(503, "Loading model", "unavailable_error")
        if url.path == "/v1/models":
            return self.reply(200, {"object": "list", "data": listing()})
        if url.path == "/props":
            if self.keyless():
                return self.refuse(401, "Invalid API Key", "authentication_error")
            if mode == "router" and (not loaded or parse_qs(url.query).get("model") != [ROUTED]):
                return self.refuse(400, "model is not loaded", "invalid_request_error")
            return self.reply(200, props())
        self.refuse(404, "File Not Found", "not_found_error")

    def do_POST(self):
        global loaded
        body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)))
        self.note(f" model={body.get('model')} effort={body.get('reasoning_effort', 'unsent')}")
        if self.keyless():
            return self.refuse(401, "Invalid API Key", "authentication_error")
        if mode == "full":
            return self.refuse(
                400, "request (41000 tokens) exceeds the available context size (32768 tokens), try increasing it",
                "exceed_context_size_error", n_prompt_tokens=41000, n_ctx=32768)
        loaded = True
        frames = [{"choices": [{"index": 0, "delta": {"content": "A llama answers."}}]},
                  {"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]},
                  {"choices": [], "usage": {"prompt_tokens": 4096, "completion_tokens": 4, "total_tokens": 4100}}]
        data = "".join(f"data: {json.dumps(frame)}\n\n" for frame in frames) + "data: [DONE]\n\n"
        self.reply(200, data.encode(), "text/event-stream")

    def log_message(self, *_args):
        pass

HTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
	smoke_on_exit kill "$!"
}
c_stub loading "$C_LOADING"
c_stub one "$C_ONE"
c_stub key "$C_KEY"
c_stub router "$C_ROUTER"
c_stub full "$C_FULL"
c_listening() {
	python3 -c "import socket, sys; s = socket.socket(); s.settimeout(0.2); sys.exit(s.connect_ex(('127.0.0.1', $1)) != 0)" 2>/dev/null
}
for port in "$C_LOADING" "$C_ONE" "$C_KEY" "$C_ROUTER" "$C_FULL"; do
	poll 5 c_listening "$port" || fail "a stub server did not start"
done

C_APP="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $APP"
C_ENV="$SMOKE_CFG/.env"
c_saved() { [ -f "$C_ENV" ] && grep -qxF "$1=$2" "$C_ENV"; }
c_logged() { grep -qF "$1" "$C_LOG"; }
# c_server SESSION — /login → Sign in with a local model → llama.cpp, the
# first row, and print its page.
c_server() {
	submit "$1" "/login"
	wait_for 5 "$1" -F "Sign in with a local model" || fail "/login did not open"
	keys "$1" 3
	wait_for 5 "$1" -F "enter connect" || fail "the list of local servers did not open"
	keys "$1" Enter
	wait_pane 5 "$1" -F "Enter your llama.cpp server URL"
}
# c_connect SESSION ADDRESS — type ADDRESS into the open page and test it.
c_connect() {
	type_text "$1" "$2"
	sleep "$SMOKE_TYPE_SETTLE"
	keys "$1" Enter
}

# ---- (a) offered among the local servers, on its own address ----
launch "$S225" 100 34 "$C_APP"
submit "$S225" "/login"
wait_for 5 "$S225" -F "Sign in with a local model" || fail "/login did not open"
keys "$S225" 3
list="$(wait_pane 5 "$S225" -F "enter connect")" || fail "the list of local servers did not open"
dump "the local servers" "$list"
expect_has "$list" -E 'llama\.cpp +◯ unconfigured' "llama.cpp is not an unconfigured row"
keys "$S225" Enter
page="$(wait_pane 5 "$S225" -F "Enter your llama.cpp server URL")" || fail "llama.cpp's page did not open"
dump "llama.cpp's page" "$page"
expect_has "$page" -F "❯ http://127.0.0.1:9931" "the field does not offer llama.cpp's own address"
expect_has "$page" -F "port 8080" "the page does not name the port older builds listen on"
expect_has "$page" -F "Install it from https://llama.app" "the page does not say where llama.cpp comes from"

# ---- (b) a server still loading its model is waited for ----
c_connect "$S225" "127.0.0.1:$C_LOADING"
loading="$(wait_pane 15 "$S225" -F "still loading its model")" || fail "a loading server was not said to be"
dump "a server still loading" "$loading"
[ ! -f "$C_ENV" ] || ! grep -q "^LLAMACPP_HOST=" "$C_ENV" || fail "a server that did not pass was saved"
keys "$S225" Escape
sleep 0.2
keys "$S225" Escape
sleep 0.2
keys "$S225" Escape
sleep 0.2

# ---- (c) a server running one model: saved, and its model named by its file ----
c_server "$S225" >/dev/null || fail "llama.cpp's page did not reopen"
c_connect "$S225" "127.0.0.1:$C_ONE"
wait_for 15 "$S225" -F "Connected to llama.cpp — 1 model · run /model to use it" ||
	fail "a running llama-server did not pass"
c_saved LLAMACPP_HOST "127.0.0.1:$C_ONE" || fail "LLAMACPP_HOST was not saved"
submit "$S225" "/model"
picker="$(wait_pane 10 "$S225" -F "[llamacpp]")" || fail "/model did not list the server's model"
dump "/model over one model" "$picker"
expect_has "$picker" -E 'Qwen3\.5-2B-Q4_K_M +\[llamacpp\]' "the model is not named by its file"
expect_lacks "$picker" -F "/home/me/models" "the model is named by the path it was loaded from"
expect_has "$picker" -F "32.8k context" "the picker does not tell the window the server runs it with"
keys "$S225" Enter
wait_for 5 "$S225" -F "◆ Qwen3.5-2B-Q4_K_M" || fail "picking the model did not select it"

# ---- (d) the thinking switch rides the request ----
submit "$S225" "$USER_MSG"
wait_summaries 15 "$S225" 1 || fail "the first turn did not settle"
c_logged "one POST /v1/chat/completions model=Qwen3.5-2B-Q4_K_M effort=unsent" ||
	fail "thinking On is the model's own default, and sends nothing"
keys "$S225" C-t
wait_for 5 "$S225" -iF "thinking: off" || fail "Ctrl+T does not offer Off"
submit "$S225" "$USER_MSG"
wait_summaries 15 "$S225" 2 || fail "the second turn did not settle"
c_logged "one POST /v1/chat/completions model=Qwen3.5-2B-Q4_K_M effort=none" ||
	fail "thinking Off did not ride the request"

# ---- (e) a key the listing alone would not have asked for ----
c_server "$S225" >/dev/null || fail "llama.cpp's page did not reopen"
c_connect "$S225" "127.0.0.1:$C_KEY"
asked="$(wait_pane 15 "$S225" -F "Enter your llama.cpp API token")" ||
	fail "a server that keeps its chat behind a key passed without one"
dump "the key step" "$asked"
type_text "$S225" "sk-llama-smoke"
sleep "$SMOKE_TYPE_SETTLE"
keys "$S225" Enter
poll 15 c_saved LLAMACPP_API_KEY "sk-llama-smoke" || fail "LLAMACPP_API_KEY was not saved"
c_saved LLAMACPP_HOST "127.0.0.1:$C_KEY" || fail "the guarded server's address was not saved"
tmux kill-session -t "$S225" 2>/dev/null

# ---- (f) a router: what it has not loaded is learned from the turn that loads it ----
S225R="${S}_llamacpp_router"
launch "$S225R" 100 34 "env LLAMACPP_HOST=127.0.0.1:$C_ROUTER $C_APP"
submit "$S225R" "/model"
routed="$(wait_pane 10 "$S225R" -F "gemma-4-E4B-it-GGUF:Q4_K_M")" || fail "/model did not list the router's model"
dump "/model over a router" "$routed"
expect_lacks "$routed" -F "still-downloading" "/model offers a model still downloading"
expect_lacks "$routed" -F "a-voice" "/model offers a speech model"
type_text "$S225R" "gemma"
sleep "$SMOKE_TYPE_SETTLE"
keys "$S225R" Enter
wait_for 5 "$S225R" -F "◆ ggml-org/gemma-4-E4B-it-GGUF:Q4_K_M" || fail "picking the router's model did not select it"
! c_logged "router GET /props" || fail "a model that is not loaded was asked about"
submit "$S225R" "$USER_MSG"
wait_summaries 15 "$S225R" 1 || fail "the router's turn did not settle"
c_logged "router POST /v1/chat/completions model=ggml-org/gemma-4-E4B-it-GGUF:Q4_K_M" ||
	fail "the router was not sent the name it listed"
gauge="$(wait_pane 10 "$S225R" -F "/41k")" || fail "the gauge did not take the window the loaded model runs with"
dump "the router's model, once loaded" "$gauge"
c_logged "router GET /props?model=ggml-org%2Fgemma-4-E4B-it-GGUF%3AQ4_K_M&autoload=false" ||
	fail "the loaded model's props were not read, or were asked for in a way that loads it"
keys "$S225R" C-t
wait_for 5 "$S225R" -iF "thinking: high" || fail "Ctrl+T does not step through the template's levels"
tmux kill-session -t "$S225R" 2>/dev/null

# ---- (g) a prompt longer than the window says what to restart with ----
S225F="${S}_llamacpp_full"
launch "$S225F" 100 34 "env ALTER_ZERO_PROVIDER=llamacpp ALTER_ZERO_MODEL=Qwen3.5-2B-Q4_K_M LLAMACPP_HOST=127.0.0.1:$C_FULL $C_APP"
submit "$S225F" "$USER_MSG"
full="$(wait_pane 15 "$S225F" -F "context window of 32768 tokens")" || fail "the overflow was not explained"
dump "a prompt longer than the window" "$full"
expect_has "$full" -F -e "--ctx-size 65536" "the advice does not name a size to restart with"
tmux kill-session -t "$S225F" 2>/dev/null
note "llama.cpp is offered, named by its model's file, asked for its key, steered by its template, learned from the turn that loads it, and explained when its window is too small"
