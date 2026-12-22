#!/usr/bin/env bash
# Phase 205 — /recap says where the conversation stands

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The recap a user asks for (docs/slash-commands/recap.md). `/recap` asks the
# backend where the conversation stands, says so in the strip while the
# answer is on its way, and leaves it as a cell the model never reads. Esc
# cancels it, and so does the next message. The offline demo takes 1.5 s
# over one; a stub provider then shows what a real one is sent, that it is
# billed to the session, and what a failure says to a user who asked and to
# one who did not. Phase 206 covers the recap written for a user who is away.
S205="${S}_recap"
RC_CELL='^● Recap$'
RC_ROW='● Recapping the conversation… (esc to cancel)'

# cells SESSION — how many recaps the conversation holds, scrollback included.
cells() { pane "$1" -S -400 | grep -cE "$RC_CELL"; }

launch "$S205" 90 40 "env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=1500 ALTER_ZERO_CHUNK_DELAY_MS=5 $BIN"

# 1. Nothing said yet: a toast, and nothing asked.
submit "$S205" "/recap"
empty="$(wait_pane 5 "$S205" -F "Nothing to recap")" ||
	fail "/recap in an empty conversation said nothing"

# 2. Mid-turn it is refused: the turn is about to change what it would say.
submit "$S205" "show me a table"
wait_for 5 "$S205" -F "esc to interrupt" || fail "the first turn never started"
submit "$S205" "/recap"
busy="$(wait_pane 3 "$S205" -F "/recap is disabled while a task is in progress")" ||
	fail "mid-turn /recap was not refused"
wait_summaries 30 "$S205" 1 -S -400 >/dev/null || fail "the first turn never finished"

# 3. Between turns: the strip says it is being written, then the cell lands
#    and the row is gone.
submit "$S205" "/recap"
writing="$(wait_pane 3 "$S205" -F "$RC_ROW")" || fail "no row while the recap was written"
dump "the recap being written" "$writing"
written="$(wait_settled 10 "$S205" -E "$RC_CELL")" || fail "the recap never landed"
dump "the recap" "$written"

# 4. Esc cancels one, keeps the draft typed meanwhile, and nothing lands
#    after it.
submit "$S205" "/recap"
wait_for 3 "$S205" -F "$RC_ROW" || fail "no row for the second /recap"
type_text "$S205" "a draft"
wait_for 3 "$S205" -F "❯ a draft" || fail "the composer took no text while a recap was written"
keys "$S205" Escape
row_gone() { ! pane_has "$S205" -F "Recapping"; }
poll 1 row_gone || fail "Esc did not cancel the recap"
sleep 2
cancelled="$(pane "$S205")"
dump "after Esc" "$cancelled"
after_esc="$(cells "$S205")"
keys "$S205" C-u

# 5. A message sent while one is being written ends it: what it would say is
#    already out of date.
submit "$S205" "/recap"
wait_for 3 "$S205" -F "$RC_ROW" || fail "no row for the third /recap"
submit "$S205" "another table please"
wait_for 3 "$S205" -F "esc to interrupt" || fail "the message sent over a recap started no turn"
overtaken="$(pane "$S205")"
wait_summaries 30 "$S205" 2 -S -400 >/dev/null || fail "the second turn never finished"
after_turn="$(cells "$S205")"

# 6. The model never reads it: Ctrl+D counts the messages of the context as
#    sent, and these are the two turns' four.
keys "$S205" C-d
context="$(wait_pane 5 "$S205" -E '^─ [0-9]+ messages')" || fail "Ctrl+D never opened"
dump "Ctrl+D" "$context"
keys "$S205" C-d
wait_for 5 "$S205" -E '^❯' || fail "Ctrl+D never closed"

# 7. The conversation keeps it: --continue draws it again.
keys "$S205" C-c C-c
wait_gone 5 "$S205" || fail "the first instance did not quit"
tmux kill-session -t "$S205" 2>/dev/null
launch "$S205" 90 40 "env $CFG_ENV_NOHIST $BIN --continue"
resumed="$(pane "$S205" -S -400)"
dump "--continue" "$resumed"
tmux kill-session -t "$S205" 2>/dev/null

note "/recap: the refusals, the row, the cell, Esc, a message over it, the context, --continue"
expect_lacks "$empty" -F "Recapping" "an empty conversation was recapped"
expect_lacks "$busy" -F "Recapping" "a recap was written mid-turn"
expect_has "$written" -F "  ⎿  You last asked for “show me a table”." "the cell does not say where the conversation stands"
expect_has "$written" -E "^     Next: Sign in with /login" "the cell has no next step under its text"
expect_lacks "$written" -F "Recapping" "the row stayed after the recap landed"
# The cell, one blank row, the box: the strip gave its two rows back.
expect_has "$(grep -A2 -E '^     Next: ' <<<"$written" | sed -n 2p)" -E '^ *$' "no blank row under the cell"
expect_has "$(grep -A2 -E '^     Next: ' <<<"$written" | sed -n 3p)" -E '^─+' "the box does not sit under the cell"
expect_eq "$after_esc" "1" "a cancelled recap landed all the same"
expect_has "$cancelled" -F "❯ a draft" "Esc took the draft along with the recap"
expect_lacks "$cancelled" -F "Recap failed" "a cancelled recap was reported as a failure"
expect_lacks "$overtaken" -F "Recapping" "a turn did not end the recap being written"
expect_eq "$after_turn" "1" "a recap the conversation had moved on from landed"
expect_has "$context" -E '^─ 4 messages' "the model reads the recap"
expect_has "$resumed" -F "  ⎿  You last asked for “show me a table”." "--continue lost the recap"

# ===== a real request =====

# Every request is kept, and a recap's told from a turn's by the transcript
# it carries. A file named `refuse` makes the provider turn recaps down.
python3 - "$SMOKE_TMP" <<'PY' &
import json, pathlib, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

root = pathlib.Path(sys.argv[1])
count = {"turn": 0, "recap": 0}
RECAP = {"summary": "You are asking the stub for answers and it gives them.",
         "next_step": "Ask it for one more"}

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        self.answer(200, b'{"object":"list","data":[{"id":"stub-model"}]}', "application/json")

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        kind = "recap" if "<conversation>" in str(body["messages"][-1]["content"]) else "turn"
        count[kind] += 1
        if kind == "recap" and (root / "refuse").exists():
            self.answer(400, b'{"error":{"message":"No recaps today"}}', "application/json")
        else:
            text = json.dumps(RECAP) if kind == "recap" else f"Answer {count[kind]}"
            usage = {"prompt_tokens": 500, "completion_tokens": 40, "total_tokens": 540}
            frames = [{"choices": [{"delta": {"content": text}}]},
                      {"choices": [{"delta": {}, "finish_reason": "stop"}]}]
            if kind == "recap":
                frames.append({"choices": [], "usage": usage})
            data = "".join("data: %s\n\n" % json.dumps(frame) for frame in frames)
            self.answer(200, (data + "data: [DONE]\n\n").encode(), "text/event-stream")
        written = root / f"{kind}-{count[kind]}.tmp"
        written.write_text(json.dumps(body))
        written.rename(written.with_suffix(".json"))

    def answer(self, status, data, kind):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass

server = HTTPServer(("127.0.0.1", 0), Stub)
(root / "port").write_text(str(server.server_port))
server.serve_forever()
PY
smoke_on_exit kill "$!"
wait_file 5 "$SMOKE_TMP/port" -E '^[0-9]+$' || { fail "the provider did not start"; exit 1; }
cat >"$SMOKE_TMP/providers.toml" <<EOF2
[providers.stub]
name = "Stub"
[providers.stub.kwargs]
api_base = "http://127.0.0.1:$(cat "$SMOKE_TMP/port")/v1"
EOF2
STUB="${S}_stub"
STUB_SESSIONS="$(mktemp -d "$SMOKE_TMP/stub.XXXXXX")"
STUB_ENV="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$STUB_SESSIONS ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in"
launch "$STUB" 90 40 "$STUB_ENV $BIN"

# 8. The session's own model writes it, with no tools, from what was said.
submit "$STUB" "first question"
wait_for 10 "$STUB" -F "Answer 1" || fail "the stub never answered the first turn"
wait_summaries 10 "$STUB" 1 >/dev/null || fail "the stub's first turn never finished"
submit "$STUB" "/recap"
real="$(wait_settled 10 "$STUB" -E "$RC_CELL")" || fail "the stub's recap never landed"
dump "a provider's recap" "$real"
wait_file 5 "$SMOKE_TMP/recap-1.json" -F "stub-model" || fail "the stub kept no recap request"
asked="$(python3 - "$SMOKE_TMP/recap-1.json" "$SMOKE_ROOT/prompts/recap.md" <<'PY'
import json, pathlib, sys
body = json.loads(pathlib.Path(sys.argv[1]).read_text())
system, user = body["messages"]
print("model", body["model"])
print("tools", "tools" in body)
print("system", system["content"].strip() == pathlib.Path(sys.argv[2]).read_text().strip())
print(user["content"])
PY
)"
dump "the request" "$asked"

# 9. It is billed to the session, on /context's ledger: the turn's request
#    and the recap's, whose tokens alone the stub reports.
submit "$STUB" "/context"
ledger="$(wait_pane 5 "$STUB" -F "Since launch")" || fail "/context shows no ledger after a recap"
dump "/context" "$ledger"
keys "$STUB" Escape
wait_for 5 "$STUB" -E '^❯' || fail "/context never closed"

# 10. A refusal is said to the user who asked.
for turn in 2 3; do
	submit "$STUB" "question $turn"
	wait_for 10 "$STUB" -F "Answer $turn" || fail "the stub never answered turn $turn"
	wait_summaries 10 "$STUB" "$turn" -S -400 >/dev/null || fail "the stub's turn $turn never finished"
done
touch "$SMOKE_TMP/refuse"
submit "$STUB" "/recap"
refused="$(wait_pane 10 "$STUB" -F "Recap failed: ")" || fail "a failed recap went unsaid"
dump "a recap refused" "$refused"
keys "$STUB" C-c C-c
wait_gone 5 "$STUB" || fail "the stub's first instance did not quit"
tmux kill-session -t "$STUB" 2>/dev/null

# 11. And to nobody when nobody asked. The resumed conversation knows its own
#     turns and recap, so with a second's wait one is due at once; a refusal
#     leaves the screen as it was, and is the only try until a key is pressed.
launch "$STUB" 90 40 "$STUB_ENV ALTER_ZERO_AUTO_RECAP_SECS=1 $BIN --continue"
wait_file 10 "$SMOKE_TMP/recap-3.json" -F "question 3" || fail "a resumed conversation was not recapped for a user who is away"
sleep 2.5
silent="$(pane "$STUB")"
dump "refused with nobody there" "$silent"
[ ! -e "$SMOKE_TMP/recap-4.json" ] || fail "one absence was tried twice"
silent_cells="$(cells "$STUB")"
rm "$SMOKE_TMP/refuse"
keys "$STUB" Left
second_cell() { [ "$(cells "$STUB")" = 2 ]; }
poll 10 second_cell || fail "a key did not start the wait over"
tmux kill-session -t "$STUB" 2>/dev/null

note "a real request: the model, no tools, what was said, its bill, a failure"
expect_has "$real" -F "  ⎿  You are asking the stub for answers and it gives them." "the model's summary is not in the cell"
expect_has "$real" -E "^     Next: Ask it for one more$" "the model's next step is not in the cell"
expect_has "$asked" -Fx "model stub-model" "the recap was not asked of the session's model"
expect_has "$asked" -Fx "tools False" "the recap's request offers tools"
expect_has "$asked" -Fx "system True" "the recap was asked under another prompt"
expect_has "$asked" -Fx "<user>first question</user>" "the request lacks the user's message"
expect_has "$asked" -Fx "<assistant>Answer 1</assistant>" "the request lacks the reply"
expect_has "$ledger" -E "Since launch +1 request · 500 in · 40 out" "the recap was not billed to the session"
expect_has "$refused" -F "No recaps today" "the toast does not say why"
expect_lacks "$refused" -F "Recapping" "the row stayed after the recap failed"
expect_lacks "$silent" -F "Recap failed" "a failure was reported to nobody"
expect_eq "$silent_cells" "1" "a refused recap left a cell"
