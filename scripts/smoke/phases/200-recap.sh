#!/usr/bin/env bash
# Phase 200 — /recap catches up between turns with automatic recaps off
#
# Hold a turn and a recap at the loopback provider while the composer
# handles another /recap. Check the progress gap at two widths, model
# selection, transient retry, fenced JSON, safe failures, focus events,
# cancellation by a message, shell command or /compact, and isolation
# from later model input. A filter and a reasoning overrun must each
# explain why an otherwise valid answer never reaches the conversation.
# See docs/slash-commands/recap.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The bullet blinks. The text stays one blank row above the composer rule.
expect_recap_gap() {
	[[ "$1" == *$'Recapping…\n\n───'* ]] || fail "expected one blank row under Recapping… at $2 columns"
}

S200="${S}_recap"
python3 - "$SMOKE_TMP" <<'PY' &
import itertools, json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

root = Path(sys.argv[1])
requests = itertools.count(1)
replies = [
    "The parser passed.",
    503,
    '```json\n{"summary":"Parser checks finished.","next_action":"Review the report."}\n```',
    '{"summary":"First guess"} {"summary":"Another guess"}',
    401,
    "Follow-up received.",
    '{"summary":"Stale recap from the old session","next_action":null}',
    "First answer in the new session.",
    '{"summary":"Unconfirmed answer","next_action":null}',
    '{"summary":"Outdated after sending","next_action":null}',
    "New message received.",
    '{"summary":"Filtered answer","next_action":null}',
    '{"summary":"Over-budget answer","next_action":null}',
    '{"summary":"Recovered after the overrun","next_action":null}',
    '{"summary":"Outdated before the shell command","next_action":null}',
    '{"summary":"Outdated before compaction","next_action":null}',
    "Summary of the parser checks.",
]

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        self.reply(b'{"data":[{"id":"stub-model"}]}', "application/json")

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        n = next(requests)
        (root / f"request-{n}").write_text(json.dumps(body))
        if n > len(replies):
            self.send_error(400, "Unexpected request")
            return
        if n in (1, 2, 7, 10, 15, 16):
            deadline = time.monotonic() + 20
            while not (root / f"release-{n}").exists():
                if time.monotonic() >= deadline:
                    self.send_error(400, "Request was never released")
                    return
                time.sleep(0.05)
        if isinstance(replies[n - 1], int):
            self.send_error(replies[n - 1], "Sensitive provider detail")
            return
        if n == 9:
            # Clean HTTP EOF, but no finish_reason or [DONE]. Even valid
            # JSON must stay out of the transcript until completion.
            frame = {"choices": [{"delta": {"content": replies[n - 1]}}]}
            self.reply(f"data: {json.dumps(frame)}\n\n".encode(), "text/event-stream")
            return
        reason = "content_filter" if n == 12 else "stop"
        frames = [{"choices": [{"delta": {"content": replies[n - 1]}}]},
                  {"choices": [{"delta": {}, "finish_reason": reason}]}]
        if n == 13:
            # Each chunk fits. The last one crosses the cumulative 128 KiB cap.
            chunk = {"choices": [{"delta": {"reasoning_content": "x" * 2048}}]}
            frames[:0] = [chunk] * 65
        data = "".join(f"data: {json.dumps(frame)}\n\n" for frame in frames)
        try:
            self.reply((data + "data: [DONE]\n\n").encode(), "text/event-stream")
        except ConnectionError:
            if n not in (7, 10, 13, 15, 16):  # A cancelled recap can close the connection.
                raise

    def reply(self, data, kind):
        self.send_response(200)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_args):
        pass

server = ThreadingHTTPServer(("127.0.0.1", 0), Stub)
(root / "port").write_text(str(server.server_port))
server.serve_forever()
PY
smoke_on_exit kill "$!"
if ! wait_file 5 "$SMOKE_TMP/port" -E '^[0-9]+$'; then
	fail "the loopback provider never started"
	exit 1
fi
cat >"$SMOKE_TMP/providers.toml" <<TOML
[providers.stub]
name = "Stub"
api_key_env = "STUB_API_KEY"
[providers.stub.kwargs]
api_base = "http://127.0.0.1:$(cat "$SMOKE_TMP/port")/v1"
TOML
# Drop both the inherited and explicit overrides to test the real default.
expect_has "$APP_ABS" -F ' ALTER_ZERO_AUTO_RECAP=0 ' "the shared launch should disable automatic recaps"
APP200="${APP_ABS/ ALTER_ZERO_AUTO_RECAP=0/}"
launch -c "$(work_dir)" "$S200" 100 40 "env -u ALTER_ZERO_AUTO_RECAP NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model ALTER_ZERO_RECAP_MODEL=loopback-recap STUB_API_KEY=stand-in $APP200"

submit "$S200" /recap
wait_for 5 "$S200" -F "Nothing to recap" || fail "empty history was not explained"
# A terminal's focus reports must leave the next key alone.
tmux send-keys -t "$S200" -H 1b 5b 4f 1b 5b 49
type_text "$S200" x
wait_for 5 "$S200" -xF "❯ x" || fail "a focus report changed the draft"
keys "$S200" BSpace
submit "$S200" /settings
wait_for 5 "$S200" -F "Type to search" || fail "/settings did not open"
type_text "$S200" recap
wait_for 5 "$S200" -E '→ Automatic recaps +true' || fail "automatic recaps did not start on"
keys "$S200" Enter
off="$(wait_pane 5 "$S200" -E '→ Automatic recaps +false')" || fail "Enter did not turn automatic recaps off"
dump "manual recaps only" "$off"
keys "$S200" Escape
wait_for 5 "$S200" -F "Hide thinking" || fail "Esc did not clear the search"
keys "$S200" Escape
wait_for 5 "$S200" -E '^❯' || fail "Esc did not close /settings"
wait_file 5 "$SMOKE_CFG/settings.json" -E '"auto_recap": *false' || fail "the opt-out was not recorded"

submit "$S200" "Check the parser"
wait_file 10 "$SMOKE_TMP/request-1" -F "Check the parser" || fail "the turn never reached the provider"
submit "$S200" /recap
busy="$(wait_pane 5 "$S200" -F "/recap is disabled while a task is in progress")" || fail "busy /recap was not refused"
dump "during a turn" "$busy"
touch "$SMOKE_TMP/release-1"
wait_summaries 10 "$S200" 1 >/dev/null || fail "the first turn never finished"

submit "$S200" /recap
progress="$(wait_pane 5 "$S200" -F "Recapping…")" || fail "manual progress never appeared"
dump "waiting for a recap" "$progress"
expect_recap_gap "$progress" 100
submit "$S200" /recap
wait_for 5 "$S200" -F "A recap is already in progress" || fail "duplicate /recap was not refused"
touch "$SMOKE_TMP/release-2"
result="$(wait_pane 10 "$S200" -F "Next: Review the report.")" || fail "the next step never appeared"
dump "the local notice" "$result"
expect_has "$result" -xF "● Recap" "the notice has no heading"
expect_has "$result" -xF "  ⎿  Parser checks finished." "the notice lost its summary"
expect_lacks "$result" -F "Recapping…" "progress remained after success"
keys "$S200" C-o
transcript="$(wait_pane 5 "$S200" -F "T R A N S C R I P T")" || fail "Ctrl+O did not open the transcript"
dump "the recap in the transcript" "$transcript"
expect_has "$transcript" -F "Next: Review the report." "the transcript lost the next step"
keys "$S200" C-o
wait_for 5 "$S200" -E '^  ◆ stub-model( |$)' || fail "Ctrl+O did not return to the conversation"

submit "$S200" /recap
failure="$(wait_pane 10 "$S200" -F "Recap failed: invalid model response — try /recap again")" || fail "malformed JSON failed silently"
dump "ambiguous answer" "$failure"
expect_lacks "$failure" -F "First guess" "the malformed reply leaked onto the screen"

submit "$S200" /recap
denied="$(wait_pane 10 "$S200" -F "Recap failed: HTTP 401 — check access with /login")" || fail "the provider error lost its cause"
expect_lacks "$denied" -F "Sensitive provider detail" "the provider response leaked onto the screen"
expect_lacks "$denied" -F "Recapping…" "progress remained after failure"
submit "$S200" "Continue checking"
followup="$(wait_summaries 10 "$S200" 2)" || fail "the follow-up never finished"
dump "the next ordinary turn" "$followup"
expect_has "$followup" -F "Follow-up received." "an unexpected request took the follow-up's place"
expect_eq "$(grep -cxF '● Recap' <<<"$followup")" 1 "the conversation should have one recap"

for request in "$SMOKE_TMP"/request-{2,3,4,5}; do
	expect_file_has "$request" -F '<user>Check the parser</user>\n<assistant>The parser passed.</assistant>' "recap missed the visible exchange"
	expect_file_has "$request" -F '"model": "loopback-recap"' "recap missed its model override"
	expect_file_lacks "$request" -F '"tools"' "recap was offered tools"
	expect_file_lacks "$request" -F "Parser checks finished." "a local recap reached another recap"
done
for request in "$SMOKE_TMP"/request-{1,6}; do
	expect_file_has "$request" -F '"model": "stub-model"' "recap changed the model for ordinary turns"
done
expect_file_has "$SMOKE_TMP/request-6" -F "Continue checking" "the follow-up did not reach the provider"
expect_file_lacks "$SMOKE_TMP/request-6" -F "Parser checks finished." "a local recap reached the model"
rollout="$(find "$SMOKE_SESSIONS" -name 'rollout-*.jsonl' | head -1)"
wait_file 5 "${rollout:-/nonexistent}" -F "Follow-up received." || fail "the rollout missed the follow-up"
expect_file_has "$rollout" -F '"role":"local","text":"Recap\nParser checks finished.\nNext: Review the report."' "the recap was not saved as a local notice"
expect_file_lacks "$rollout" -F '"/recap"' "the command became a user message"

# Clear while the provider still holds the old conversation's reply.
submit "$S200" /recap
wait_file 5 "$SMOKE_TMP/request-7" -F "Continue checking" || fail "the last recap never started"
submit "$S200" /clear
type_text "$S200" "Start again"
cleared="$(wait_pane 5 "$S200" -F "❯ Start again")" || fail "the new composer was unavailable"
expect_lacks "$cleared" -F "Recapping…" "progress survived /clear"
touch "$SMOKE_TMP/release-7"
keys "$S200" Enter
fresh="$(wait_pane 10 "$S200" -F "First answer in the new session.")" || fail "the new conversation never settled"
dump "after cancelling the old recap" "$fresh"
expect_lacks "$fresh" -F "● Recap" "a recap followed the user into the new conversation"
wait_summaries 10 "$S200" 1 >/dev/null || fail "the new turn never finished"

submit "$S200" /recap
partial="$(wait_pane 5 "$S200" -F "Recap failed: incomplete model response")" || fail "an unfinished response was accepted"
expect_lacks "$partial" -F "Unconfirmed answer" "an unfinished reply reached the conversation"
expect_lacks "$partial" -F "Recapping…" "progress survived the unfinished response"

# A draft leaves the manual request alone. Sending it replaces progress
# with a transient explanation and starts the turn without waiting.
submit "$S200" /recap
wait_file 5 "$SMOKE_TMP/request-10" -F "First answer in the new session." || fail "the pending recap never started"
tmux resize-window -t "$S200" -x 72 -y 40
type_text "$S200" "Keep working"
draft="$(wait_settled 5 "$S200" -F "❯ Keep working")" || fail "could not edit during a recap"
dump "editing during a recap at 72 columns" "$draft"
expect_has "$draft" -F "Recapping…" "editing cancelled the manual recap"
expect_recap_gap "$draft" 72
keys "$S200" Enter
wait_file 5 "$SMOKE_TMP/request-11" -F "Keep working" || fail "the pending recap blocked the next turn"
sent="$(wait_pane 5 "$S200" -F "Recap cancelled when you sent a message")" || fail "sending a message cancelled the manual recap silently"
expect_lacks "$sent" -F "Recapping…" "progress survived sending a message"
touch "$SMOKE_TMP/release-10"
settled="$(wait_summaries 10 "$S200" 2)" || fail "the new message never settled"
expect_has "$settled" -F "New message received." "the new turn lost its reply"
expect_lacks "$settled" -F "Outdated after sending" "the superseded recap reached the conversation"
tmux resize-window -t "$S200" -x 100 -y 40

# The filter wins over [DONE], even after a complete JSON object.
submit "$S200" /recap
filtered="$(wait_pane 5 "$S200" -F "Recap failed: provider filtered the reply — check the provider policy")" || fail "the provider filter lost its explanation"
dump "filtered recap" "$filtered"
expect_lacks "$filtered" -F "Filtered answer" "a filtered answer reached the conversation"

# The reasoning cap stops this request alone. A fresh /recap can still run.
submit "$S200" /recap
overrun="$(wait_pane 5 "$S200" -F "Recap failed: reasoning exceeded 128 KiB — try another model")" || fail "excessive reasoning did not stop the recap with an explanation"
dump "reasoning overrun" "$overrun"
expect_lacks "$overrun" -F "Over-budget answer" "the reply outlived the reasoning cap"
submit "$S200" /recap
recovered="$(wait_pane 5 "$S200" -F "⎿  Recovered after the overrun")" || fail "the next recap could not run after cancellation"
expect_lacks "$recovered" -F "Recapping…" "progress remained after recovery"

# Both non-message commands revoke the worker. The toast explains why
# progress vanished, and neither command waits for the old provider call.
submit "$S200" /recap
wait_file 5 "$SMOKE_TMP/request-15" -F "loopback-recap" || fail "the pre-shell recap never started"
submit "$S200" '!printf "SHELL_%s\n" Done'
shell="$(wait_settled 5 "$S200" -F "SHELL_Done")" || fail "the pending recap blocked the shell command"
expect_has "$shell" -F "Recap cancelled when you ran a shell command" "a shell command cancelled the recap silently"
expect_lacks "$shell" -F "Recapping…" "progress survived the shell command"
touch "$SMOKE_TMP/release-15"

submit "$S200" /recap
wait_file 5 "$SMOKE_TMP/request-16" -F "loopback-recap" || fail "the pre-compaction recap never started"
submit "$S200" /compact
compacted="$(wait_pane 5 "$S200" -F "Context compacted")" || fail "the pending recap blocked compaction"
expect_has "$compacted" -F "Recap cancelled when you started /compact" "/compact cancelled the recap silently"
expect_lacks "$compacted" -F "Recapping…" "progress survived compaction"
expect_lacks "$compacted" -F "Outdated before" "a cancelled recap reached the conversation"
touch "$SMOKE_TMP/release-16"
