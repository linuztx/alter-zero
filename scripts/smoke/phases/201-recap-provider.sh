#!/usr/bin/env bash
# Phase 201 — /recap through a real provider: its own model, a retry, a fence, a refusal, never in context

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The recap over the real backend (docs/sessions/recap.md), where phase 200
# drives the offline demo. A loopback provider answers each request in turn
# and records its body, so the phase sees what is sent as well as what is
# shown:
#
#   1. a turn's reply;
#   2. the recap's first try, a 503 — retried, as a provider hiccup is;
#   3. the retry, its JSON in a code fence — read through the fence, and
#      asked of ALTER_ZERO_RECAP_MODEL with no tools;
#   4. a second /recap, a 401 — not retried, and the toast says why;
#   5. the next turn, whose request must not carry the recap: it is the
#      user's catch-up, never the model's context;
#   6. a recap held at the provider while /clear wipes the conversation —
#      its late answer never lands in the new one;
#   7. the new conversation's first reply.
S201="${S}_recapprovider"
RP_DIR="$SMOKE_TMP/recapprovider"
mkdir -p "$RP_DIR"
python3 - "$RP_DIR" <<'PY' &
import itertools, json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

root = Path(sys.argv[1])
count = itertools.count(1)
replies = {
    1: "The parser passed.",
    2: 503,
    3: '```json\n{"summary": "The parser passed its checks.", "next_action": "Review the report."}\n```',
    4: 401,
    5: "Noted.",
    6: '{"summary": "A recap of the wiped conversation", "next_action": null}',
    7: "Fresh start.",
}
held = {6}

class Provider(BaseHTTPRequestHandler):
    def do_GET(self):
        self.answer(b'{"data": [{"id": "loopback-model"}]}', "application/json")

    def do_POST(self):
        body = self.rfile.read(int(self.headers["content-length"]))
        n = next(count)
        (root / f"request-{n}.json").write_bytes(body)
        reply = replies.get(n)
        if reply is None:
            self.send_error(400, "unexpected request")
            return
        if n in held:
            deadline = time.monotonic() + 20
            while not (root / f"release-{n}").exists() and time.monotonic() < deadline:
                time.sleep(0.05)
        if isinstance(reply, int):
            self.send_error(reply, "provider says no")
            return
        frames = [
            {"choices": [{"delta": {"content": reply}}]},
            {"choices": [{"delta": {}, "finish_reason": "stop"}]},
        ]
        data = "".join(f"data: {json.dumps(f)}\n\n" for f in frames) + "data: [DONE]\n\n"
        try:
            self.answer(data.encode(), "text/event-stream")
        except ConnectionError:
            pass  # a cancelled request hangs up first

    def answer(self, data, kind):
        self.send_response(200)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_):
        pass

server = ThreadingHTTPServer(("127.0.0.1", 0), Provider)
(root / "port").write_text(str(server.server_port))
server.serve_forever()
PY
smoke_on_exit kill "$!"
wait_file 5 "$RP_DIR/port" -E '^[0-9]+$' || fail "the loopback provider never started"
cat >"$RP_DIR/providers.toml" <<TOML
[providers.loopback]
name = "Loopback"
api_key_env = "LOOPBACK_API_KEY"
[providers.loopback.kwargs]
api_base = "http://127.0.0.1:$(cat "$RP_DIR/port")/v1"
TOML
launch -c "$(work_dir)" "$S201" 100 40 "env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_PROVIDERS_FILE=$RP_DIR/providers.toml ALTER_ZERO_PROVIDER=loopback ALTER_ZERO_MODEL=loopback-model ALTER_ZERO_RECAP_MODEL=loopback-recap LOOPBACK_API_KEY=stand-in $APP_ABS"

# 1. A turn.
submit "$S201" "Check the parser"
wait_summaries 15 "$S201" 1 >/dev/null || fail "the first turn never finished"

# 2–3. /recap: the 503 is retried, and the fenced answer is read.
submit "$S201" "/recap"
recap="$(wait_pane 15 "$S201" -F "Next: Review the report.")" ||
	fail "the recap never landed after its retry"
dump "the recap, after a retry" "$recap"
expect_has "$recap" -E '^● Recap$' "the recap has no heading cell"
expect_has "$recap" -F "The parser passed its checks." "the fenced summary was not read"
wait_file 5 "$RP_DIR/request-3.json" -F '"model":"loopback-recap"' ||
	fail "the retry did not ask ALTER_ZERO_RECAP_MODEL"
expect_file_has "$RP_DIR/request-2.json" -F '"model":"loopback-recap"' "the recap did not ask ALTER_ZERO_RECAP_MODEL"
expect_file_lacks "$RP_DIR/request-3.json" -F '"tools"' "the recap request offered tools"
expect_file_has "$RP_DIR/request-3.json" -F '<user>Check the parser</user>' "the recap did not read the conversation"
expect_file_has "$RP_DIR/request-3.json" -F '<assistant>The parser passed.</assistant>' "the recap did not read the reply"

# 4. A refused recap says why, and is not asked again.
submit "$S201" "/recap"
refused="$(wait_pane 10 "$S201" -F "Recap failed:")" || fail "a refused recap raised no toast"
dump "a refused recap" "$refused"
expect_has "$refused" -F "Recap failed: HTTP 401" "the failure toast does not say why"
expect_lacks "$refused" -F "DOCTYPE" "the failure toast shows the provider's error page"
expect_lacks "$refused" -F "provider says no" "the failure toast shows the provider's words"

# 5. The next turn's request does not carry the recap.
submit "$S201" "Next step"
wait_summaries 15 "$S201" 2 >/dev/null || fail "the second turn never finished"
expect_file_has "$RP_DIR/request-5.json" -F "Next step" "request 5 is not the second turn"
expect_file_lacks "$RP_DIR/request-5.json" -F "The parser passed its checks." "the recap reached the model's context"
expect_file_lacks "$RP_DIR/request-5.json" -F "Review the report." "the recap's next step reached the model's context"

# 6. A recap held at the provider, then /clear: its late answer is dropped.
submit "$S201" "/recap"
wait_file 5 "$RP_DIR/request-6.json" -F "Next step" || fail "the third recap was never asked"
wait_for 5 "$S201" -F "Recapping…" || fail "the held recap showed no row"
submit "$S201" "/clear"
wait_for 5 "$S201" -E '^❯ *$' || fail "/clear did not settle"
touch "$RP_DIR/release-6"
submit "$S201" "hello again"
wait_for 15 "$S201" -F "Fresh start." || fail "the new conversation's turn never answered"
after="$(pane "$S201" -S -200)"
dump "after /clear" "$after"
expect_lacks "$after" -F "A recap of the wiped conversation" "a recap of the wiped conversation landed in the new one"
expect_lacks "$after" -F "Recapping…" "the cleared recap's row outlived /clear"
