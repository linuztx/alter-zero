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
#       levels its template takes, with no trip through /model. Put back to
#       rest under another `--ctx-size`, it is gauged at that, and keeps the
#       levels the router no longer tells;
#   (g) a prompt longer than the window ends the turn on the `--ctx-size` to
#       restart the server with. The shared ALTER_ZERO_API_KEY, meant for a
#       hosted provider, is never sent to it;
#   (h) a server restarted with another template, then without its projector
#       and with it again, changes the requests that follow: a level it no
#       longer takes is not sent, nor a picture while it can see none.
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
C_MOVES="$(c_port)"
# The `--ctx-size` the router puts its model to rest under, and how the last
# server has been restarted: each read again at every request.
C_REST="$SMOKE_TMP/llamacpp.rest"
C_NOW="$SMOKE_TMP/llamacpp.now"

# c_stub MODE PORT — one stub llama-server in the background, killed at exit.
# It logs each request, a chat's with the `reasoning_effort` and the pictures
# it carried.
c_stub() {
	python3 - "$1" "$2" "$C_LOG" "$C_REST" "$C_NOW" <<'PY' &
import json, os, sys
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs, urlsplit

mode, port, log, rest, now = sys.argv[1], int(sys.argv[2]), *sys.argv[3:]
KEY = "Bearer sk-llama-smoke"
TEXT = {"input_modalities": ["text"], "output_modalities": ["text"]}
SEES = {"input_modalities": ["text", "image"], "output_modalities": ["text"]}
ROUTED = "ggml-org/gemma-4-E4B-it-GGUF:Q4_K_M"
loaded = False

def record(name, **facts):
    return {"id": name, "object": "model", "owned_by": "llamacpp", "created": 1, **facts}

def said(path):
    return open(path).read().strip() if os.path.exists(path) else ""

def routed():
    if loaded:
        return {"status": {"value": "loaded", "args": ["llama-server"]}, "context_length": 40960,
                "meta": {"n_ctx": 40960, "n_ctx_train": 131072}}
    size = said(rest)
    return {"status": {"value": "unloaded", "args": ["llama-server", *(["--ctx-size", size] if size else [])]},
            "context_length": int(size or 131072)}

def listing():
    if mode != "router":
        return [record("/home/me/models/Qwen3.5-2B-Q4_K_M.gguf", aliases=[],
                       architecture=SEES if mode == "moves" and said(now) != "blind" else TEXT,
                       meta={"n_ctx": 32768, "n_ctx_train": 262144})]
    return [
        record(ROUTED, architecture=TEXT, **routed()),
        record("still-downloading", status={"value": "downloading"}),
        record("a-voice", status={"value": "unloaded"}, context_length=8192,
               architecture={"input_modalities": ["text"], "output_modalities": ["audio"]}),
    ]

def props():
    if mode == "router":
        return {"default_generation_settings": {"n_ctx": 40960}, "chat_template": "{{ reasoning_effort }}",
                "chat_template_caps": {"supports_reasoning_effort": True,
                                       "reasoning_effort_levels": ["low", "medium", "high"]}}
    if mode == "moves" and said(now):
        return {"default_generation_settings": {"n_ctx": 32768}, "chat_template": "{{ messages }}"}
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
        key = self.headers.get("authorization", "none").removeprefix("Bearer ")
        with open(log, "a") as f:
            f.write(f"{mode} {self.command} {self.path}{extra} key={key}\n")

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
        seen = json.dumps(body.get("messages")).count('"image_url": {')
        self.note(f" model={body.get('model')} effort={body.get('reasoning_effort', 'unsent')} images={seen}")
        if self.keyless():
            return self.refuse(401, "Invalid API Key", "authentication_error")
        if mode == "full":
            return self.refuse(
                400, "request (41000 tokens) exceeds the available context size (32768 tokens), try increasing it",
                "exceed_context_size_error", n_prompt_tokens=41000, n_ctx=32768)
        loaded = not said(rest)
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
c_stub moves "$C_MOVES"
c_listening() {
	python3 -c "import socket, sys; s = socket.socket(); s.settimeout(0.2); sys.exit(s.connect_ex(('127.0.0.1', $1)) != 0)" 2>/dev/null
}
for port in "$C_LOADING" "$C_ONE" "$C_KEY" "$C_ROUTER" "$C_FULL" "$C_MOVES"; do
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
	wait_pane 5 "$1" -F "Enter your Llama.cpp server URL"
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
expect_has "$list" -E 'Llama\.cpp +◯ unconfigured' "Llama.cpp is not an unconfigured row"
keys "$S225" Enter
page="$(wait_pane 5 "$S225" -F "Enter your Llama.cpp server URL")" || fail "llama.cpp's page did not open"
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
wait_for 15 "$S225" -F "Connected to Llama.cpp — 1 model · run /model to use it" ||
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
asked="$(wait_pane 15 "$S225" -F "Enter your Llama.cpp API token")" ||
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
expect_lacks "$routed" -F "k context" "the picker tells the trained maximum as a resting model's window"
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
echo 20480 >"$C_REST"
submit "$S225R" "$USER_MSG"
wait_summaries 15 "$S225R" 2 || fail "the router's second turn did not settle"
rested="$(wait_pane 10 "$S225R" -F "/20k")" || fail "the gauge did not take the window the model will be loaded with"
dump "the router's model, back at rest" "$rested"
expect_has "$rested" -F "Q4_K_M high" "the levels read while the model ran were lost when it was put to rest"
tmux kill-session -t "$S225R" 2>/dev/null

# ---- (g) a prompt longer than the window says what to restart with ----
# A config home of its own: the one above holds the key (e) saved.
S225F="${S}_llamacpp_full"
launch "$S225F" 100 34 "env $CFG_ENV ALTER_ZERO_CONFIG_DIR=$SMOKE_TMP/llamacpp-keyless ALTER_ZERO_API_KEY=sk-for-a-cloud ALTER_ZERO_PROVIDER=llamacpp ALTER_ZERO_MODEL=Qwen3.5-2B-Q4_K_M LLAMACPP_HOST=127.0.0.1:$C_FULL NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $BIN_ABS"
submit "$S225F" "$USER_MSG"
full="$(wait_pane 15 "$S225F" -F "context window of 32768 tokens")" || fail "the overflow was not explained"
dump "a prompt longer than the window" "$full"
expect_has "$full" -F -e "--ctx-size 65536" "the advice does not name a size to restart with"
grep '^full POST' "$C_LOG" | grep -q "key=none$" || fail "the full server was not sent a chat without a key"
! grep '^full ' "$C_LOG" | grep -qF "key=sk-for-a-cloud" || fail "the shared key was sent to a local server"
tmux kill-session -t "$S225F" 2>/dev/null

# ---- (h) a server restarted with other abilities changes the next requests ----
S225M="${S}_llamacpp_moves"
C_DAY="$SMOKE_TMP/llamacpp-sessions/2026/12/30"
mkdir -p "$C_DAY"
python3 - "$C_DAY" <<'PY'
import json, struct, sys, zlib
day = sys.argv[1]
def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
with open(f"{day}/shot.png", "wb") as f:
    f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 8, 8, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress((b"\0" + b"\xc0\x20\x20" * 8) * 8)) + chunk(b"IEND", b""))
at = "2026-12-30T10:00:0{}.000Z"
rows = [
    ("session_meta", {"id": "smoke-225h", "timestamp": at.format(0), "cwd": day, "model": "dummy_model_name",
                      "originator": "alter-zero", "version": "0.1.0"}),
    ("message", {"role": "user", "text": "[Image #1] what is this", "timestamp": "10:00 AM",
                 "images": [f"{day}/shot.png"]}),
    ("message", {"role": "assistant", "text": "I cannot see it.", "timestamp": "10:00 AM"}),
]
with open(f"{day}/rollout-2026-12-30T10-00-00-225f0000.jsonl", "w") as f:
    for n, (kind, payload) in enumerate(rows):
        f.write(json.dumps({"timestamp": at.format(n), "type": kind, "payload": payload}) + "\n")
PY
launch -c "$C_DAY" "$S225M" 100 34 "env $CFG_ENV LLAMACPP_HOST=127.0.0.1:$C_MOVES ALTER_ZERO_SESSIONS_DIR=$SMOKE_TMP/llamacpp-sessions NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $BIN_ABS --resume 225f0000"
submit "$S225M" "/model"
wait_for 10 "$S225M" -F "[llamacpp]" || fail "/model did not list the moving server's model"
keys "$S225M" Enter
wait_for 5 "$S225M" -F "◆ Qwen3.5-2B-Q4_K_M" || fail "picking the moving server's model did not select it"
keys "$S225M" C-t
wait_for 5 "$S225M" -F "Q4_K_M off" || fail "Ctrl+T does not offer Off on the moving server"
# c_turn N NEXT SENT MESSAGE — restart the server as NEXT, which the session
# learns as its Nth turn ends, and check that turn's request still carried SENT.
c_turn() {
	echo "$2" >"$C_NOW"
	submit "$S225M" "$USER_MSG"
	wait_summaries 15 "$S225M" "$1" -S -300 >/dev/null || fail "the moving server's turn $1 did not settle"
	grep '^moves POST' "$C_LOG" | tail -n 1 | grep -qF " $3" || fail "$4"
}
c_sees() { wait_file 10 "$SMOKE_CFG/config.json" -E "\"vision\": ?$1" || fail "the session did not learn that the model's sight is $1"; }
c_level_gone() { ! tmux capture-pane -t "$S225M" -p | grep -qF "Q4_K_M off"; }
c_turn 1 plain "effort=none images=1" "the first request did not carry Off and the picture"
poll 10 c_level_gone || fail "a level the server no longer takes stays in the footer"
c_turn 2 blind "effort=unsent images=1" "a level the server no longer takes still rides the request"
c_sees false
c_turn 3 sees "effort=unsent images=0" "a picture the server can no longer see is still sent"
c_sees true
c_turn 4 sees "effort=unsent images=1" "a picture the server can see again is still left out of the request"
dump "what the moving server was sent" "$(grep '^moves POST' "$C_LOG")"
tmux kill-session -t "$S225M" 2>/dev/null
note "llama.cpp is offered, named by its model's file, asked for its key, steered by its template, learned from the turn that loads it, explained when its window is too small, and followed when it is restarted with other abilities"
