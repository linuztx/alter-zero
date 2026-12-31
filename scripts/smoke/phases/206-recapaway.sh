#!/usr/bin/env bash
# Phase 206 — a recap is waiting when the user comes back

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# the recap nobody asked for (docs/slash-commands/recap.md *On its own*): its
# user has been away for the Auto recap row's wait, which is five minutes for
# them, never for the rest of the suite (lib.sh) and a second or two here.
# Nobody is attached to the suite's tmux, so it reports no focus, and this
# types a terminal's own reports in. Three sessions side by side, since half
# of this is that nothing happens, which one can wait for while another works:
#   RA  has a terminal that says where the focus is;
#   RK  has one that never says, so the last key is all there is to go by. A
#       page is left open over its box, too tall for the terminal;
#   RP  has a provider: a stub that keeps each recap's request and can hold
#       its answer back, for whoever comes back, stops it or changes the
#       directory while one is being written. No step has to be quicker than
#       the recap it is about.
RA="${S}_awayfocus"
RK="${S}_awaykeys"
RP="${S}_awaystub"
RA_GO="$SMOKE_TMP/away.go"
RA_LOST=(1b 5b 4f)   # what a terminal sends as it loses the focus: ESC [ O
RA_GAINED=(1b 5b 49) # …and as it gets it back: ESC [ I
# A recap's heading, with how long it took once that is a second.
RA_CELL='^● Recap( · [0-9]+s)?$'
RA_REPO="$(work_dir app)"
git -C "$RA_REPO" init -q
git -C "$RA_REPO" -c user.name="Smoke Test" -c user.email="smoke@example.invalid" \
	commit -q --allow-empty -m "Fixture"

# away_launch SESSION ROWS WAIT [ENV…] — the app under ENV with a WAIT of
# seconds, its bytes recorded from the first in $SMOKE_TMP/SESSION.raw, its
# conversations in a directory of their own.
away_launch() {
	local sess="$1" rows="$2" wait="$3" raw="$SMOKE_TMP/$1.raw"
	shift 3
	rm -f "$RA_GO"
	: >"$raw"
	launch -c "$RA_REPO" -n "$sess" 110 "$rows" "until [ -e $RA_GO ]; do sleep 0.05; done; exec env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$SMOKE_TMP/$sess.sessions ALTER_ZERO_STARTUP_DELAY_MS=50 ALTER_ZERO_CHUNK_DELAY_MS=1 ALTER_ZERO_AUTO_RECAP_SECS=$wait $* $BIN_ABS"
	tmux pipe-pane -t "$sess" -o "cat >> $raw"
	touch "$RA_GO"
	wait_for 10 "$sess" -E '^❯' || fail "the app never came up in $sess"
}
away_focus() { tmux send-keys -t "$1" -H "${@:2}"; }
# How many recaps SESSION's files hold, whatever its screen shows.
away_count() { cat "$SMOKE_TMP/$1.sessions"/*/*/*/rollout-*.jsonl 2>/dev/null | grep -cF '"type":"recap"'; }
away_counts() { [ "$(away_count "$1")" = "$2" ]; }
# Whether SESSION's strip says that a recap is being written.
away_row() { wait_for 5 "$1" -F "● Recapping…"; }
away_no_row() { ! pane_has "$1" -F "Recapping"; }
# How many turns SESSION's file holds to their end.
away_turns() { [ "$(cat "$SMOKE_TMP/$1.sessions"/*/*/*/rollout-*.jsonl | grep -cF '"type":"summary"')" = "$2" ]; }
# away_say SESSION N TEXT — send TEXT as message N and wait for its turn.
away_say() {
	submit "$1" "$3"
	wait_summaries 20 "$1" "$2" -S -500 >/dev/null || fail "turn $2 never finished in $1"
}

# The stub answers a turn with its number and a recap with its own. A file
# named `hold` keeps a recap's answer back, and `refuse` has it turned down.
AS="$SMOKE_TMP/stub"
mkdir -p "$AS"
python3 - "$AS" <<'PY' &
import json, pathlib, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

root = pathlib.Path(sys.argv[1])
count = {"turn": 0, "recap": 0}

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        self.answer(200, b'{"object":"list","data":[{"id":"stub-model"}]}', "application/json")

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        kind = "recap" if "<conversation>" in str(body["messages"][-1]["content"]) else "turn"
        count[kind] += 1
        number = count[kind]
        kept = root / f"{kind}-{number}.tmp"
        kept.write_text(json.dumps(body))
        kept.rename(kept.with_suffix(".json"))
        while kind == "recap" and (root / "hold").exists():
            time.sleep(0.02)
        if kind == "recap" and (root / "refuse").exists():
            self.answer(400, b'{"error":{"message":"No recaps today"}}', "application/json")
            return
        text = f"Answer {number}"
        if kind == "recap":
            text = json.dumps({"summary": f"This is recap {number}.", "next_action": "Ask the stub again"})
        frames = [{"choices": [{"delta": {"content": text}}]},
                  {"choices": [{"delta": {}, "finish_reason": "stop"}]}]
        if kind == "recap":  # only these say what they cost
            frames.append({"choices": [], "usage": {"prompt_tokens": 500, "completion_tokens": 40}})
        data = "".join("data: %s\n\n" % json.dumps(frame) for frame in frames)
        self.answer(200, (data + "data: [DONE]\n\n").encode(), "text/event-stream")

    def answer(self, status, data, kind):
        try:
            self.send_response(status)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
        except OSError:
            pass  # nobody waits for a recap that was let go of

    def log_message(self, *args):
        pass

server = ThreadingHTTPServer(("127.0.0.1", 0), Stub)
(root / "port").write_text(str(server.server_port))
server.serve_forever()
PY
smoke_on_exit kill "$!"
wait_file 5 "$AS/port" -E '^[0-9]+$' || { fail "the stub provider did not start"; exit 1; }
printf '[providers.stub]\nname = "Stub"\n\n[providers.stub.kwargs]\napi_base = "http://127.0.0.1:%s/v1"\n' \
	"$(cat "$AS/port")" >"$AS/providers.toml"

away_launch "$RA" 40 1
away_launch "$RK" 14 2
away_launch "$RP" 40 1 "NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_PROVIDERS_FILE=$AS/providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in"

# 1. Three short turns each: what a conversation has before it is recapped
#    unasked. The first terminal says that it has the focus, and the last
#    provider keeps its first recap back.
away_focus "$RA" "${RA_GAINED[@]}"
touch "$AS/hold"
for turn in 1 2 3; do
	away_say "$RA" "$turn" "show me table $turn"
	away_say "$RP" "$turn" "question $turn"
	away_say "$RK" "$turn" "show me table $turn"
done
submit "$RK" "/hooks"
wait_for 5 "$RK" -F "Esc to cancel" || fail "/hooks never opened"

# 2. Back at the terminal while the recap is written is no reason to stop it:
#    its user came for just that. It is asked of the session's own model, with
#    no tools and of what was said, and a terminal that says nothing of its
#    focus was enough for it.
wait_file 10 "$AS/recap-1.json" -F "question 3" || fail "no recap was asked for where the focus is never reported"
away_focus "$RP" "${RA_GAINED[@]}"
sleep 0.3 # for the report to be read before the answer is
rm "$AS/hold"
away_back="$(wait_pane 5 "$RP" -E "$RA_CELL")" || fail "a recap was let go of because its user came back for it"
dump "back while it was written" "$away_back"
expect_has "$away_back" -F "  ⎿  This is recap 1." "the recap is not the model's"
expect_has "$away_back" -E "^     Next: Ask the stub again$" "the recap lacks its next step"
away_asked="$(python3 - "$AS/recap-1.json" "$SMOKE_ROOT/prompts/recap.md" <<'PY'
import json, pathlib, sys
body = json.loads(pathlib.Path(sys.argv[1]).read_text())
system, user = body["messages"]
print("model", body["model"])
print("tools", "tools" in body)
print("system", system["content"].strip() == pathlib.Path(sys.argv[2]).read_text().strip())
print(user["content"])
PY
)"
dump "what was asked" "$away_asked"
expect_has "$away_asked" -Fx "model stub-model" "the recap was not asked of the session's model"
expect_has "$away_asked" -Fx "tools False" "the recap's request offers tools"
expect_has "$away_asked" -Fx "system True" "the recap was asked under another prompt"
expect_has "$away_asked" -Fx "question 3" "the request lacks the user's message"
expect_has "$away_asked" -Fx "Answer 3" "the request lacks the reply"

# 3. The page left open is no reason to go without, and is not painted over:
#    the recap waits in the session, and closing the page shows it.
poll 10 away_counts "$RK" 1 || fail "no recap was written under an open page"
away_under="$(pane "$RK")"
dump "under an open page" "$away_under"
expect_eq "$(head -1 <<<"$away_under")" "  Hooks" "the page fits the terminal; this step needs one that flows"
expect_has "$away_under" -F "Esc to cancel" "the recap tore the open page"
expect_lacks "$(pane "$RK" -S -500)" -E "$RA_CELL" "the recap was written into the scrollback under an open page"
keys "$RK" Escape
away_closed="$(wait_pane 5 "$RK" -S -500 -- -E "$RA_CELL")" || fail "closing the page did not show the recap"
dump "the page closed" "$(pane "$RK")"
expect_has "$away_closed" -F "Your last message, “show me table 3”," "the recap does not tell the conversation"
expect_lacks "$away_closed" -F "Esc to cancel" "rows of the page were left behind"

# 4. By now the first terminal, which has the focus, was left as long: nobody
#    who is looked at is away, however long they type nothing. As it loses the
#    focus the wait runs and the recap lands — with nothing on screen before
#    it, not even a row that says it is being written. Its file is no newer
#    for it: --continue takes the newest, and that is whichever conversation
#    the user went to work in.
expect_eq "$(away_count "$RA")" 0 "a terminal with the focus was recapped"
poll 5 away_turns "$RA" 3 || fail "the three turns are not in the session file"
touch "$SMOKE_TMP/away.left"
away_focus "$RA" "${RA_LOST[@]}"
away_alone="$(wait_pane 10 "$RA" -E "$RA_CELL")" || fail "the terminal left alone never got its recap"
dump "left alone" "$away_alone"
expect_has "$away_alone" -F "Your last message, “show me table 3”," "the recap does not tell the conversation"
expect_file_lacks "$SMOKE_TMP/$RA.raw" -aF "Recapping" "a recap nobody asked for showed that it was being written"
poll 5 away_counts "$RA" 1 || fail "the recap nobody asked for is not in the session file"
away_newer() { [ -n "$(find "$SMOKE_TMP/$RA.sessions" -name 'rollout-*.jsonl' -newer "$SMOKE_TMP/away.left")" ]; }
poll 5 eval '! away_newer' || fail "a recap nobody asked for made its conversation the newest"
# Back, and away again over the same work: nothing new to say, which the next
# section is time enough to find out.
away_focus "$RA" "${RA_GAINED[@]}"
away_focus "$RA" "${RA_LOST[@]}"

# 5. A key is a user at work, and lets go of the recap being written: what the
#    provider says then goes nowhere. The wait starts over from the key.
touch "$AS/hold"
for turn in 4 5; do away_say "$RP" "$turn" "question $turn"; done
away_focus "$RP" "${RA_LOST[@]}"
wait_file 10 "$AS/recap-2.json" -F "question 5" || fail "no recap was asked for once the focus was lost"
type_text "$RP" "x"
wait_for 5 "$RP" -E '^❯ x$' || fail "the composer took no text while a recap was written"
rm "$AS/hold"
wait_file 10 "$AS/recap-3.json" -F "question 5" || fail "a key did not start the wait over"
wait_for 5 "$RP" -F "This is recap 3." || fail "the recap after a key never landed"
keys "$RP" BSpace
wait_for 5 "$RP" -E '^❯$' || fail "the draft was not taken back"
expect_lacks "$(pane "$RP" -S -500)" -F "This is recap 2." "a user at work was given the recap they had let go of"
expect_eq "$(away_count "$RP")" 2 "the session file does not hold the two recaps that landed"
# Both are in what the session has spent: /context says so.
submit "$RP" "/context"
away_spent="$(wait_pane 5 "$RP" -F "Since launch")" || fail "/context never opened"
dump "what they cost" "$away_spent"
expect_has "$away_spent" -E "Since launch +2 requests · 1k in · 80 out" "/context does not count the recaps' requests"
keys "$RP" Escape
poll 5 eval '! pane_has "$RP" -F "Since launch"' || fail "/context never closed"

# 6. One the user asked for shows its row, which counts while the provider
#    takes its time. Esc stops it, and nothing else: the next Esc is the
#    composer's again. A message sent meanwhile stops one too, and says so.
#    Neither is ever told. One that fails says why, in the provider's own
#    words.
touch "$AS/hold"
submit "$RP" "/recap"
away_row "$RP" || fail "/recap showed no row"
wait_for 10 "$RP" -E '^● Recapping… \([1-9][0-9]*s\)$' || fail "the row does not say how long the recap has been written for"
wait_for 10 "$RP" -E '^● Recapping… \(([2-9]|[1-9][0-9]+)s\)$' || fail "the row's clock stood still"
keys "$RP" Escape
poll 5 away_no_row "$RP" || fail "Esc left the recap being written"
expect_lacks "$(pane "$RP")" -F "Esc again to edit" "the Esc that stopped the recap primed the backtrack too"
expect_lacks "$(pane "$RP")" -F "Recap stopped" "the Esc that stopped the recap was announced to its user"
submit "$RP" "/recap"
away_row "$RP" || fail "/recap after Esc showed no row"
submit "$RP" "question 6"
away_over="$(wait_pane 5 "$RP" -F "Recap stopped: the conversation has moved on")" || fail "a message stopped the recap without a word"
dump "a message over it" "$away_over"
expect_lacks "$away_over" -F "Recapping" "the recap's row outlived the message sent over it"
wait_summaries 20 "$RP" 6 -S -500 >/dev/null || fail "turn 6 never finished"
touch "$AS/refuse"
rm "$AS/hold"
submit "$RP" "/recap"
away_refused="$(wait_pane 10 "$RP" -F "Recap failed: ")" || fail "a failed /recap went unsaid"
dump "refused" "$away_refused"
expect_has "$away_refused" -E "Recap failed: HTTP 400: No recaps today *$" "the toast does not say why in the provider's words alone"
expect_lacks "$away_refused" -F "Recapping" "the row stayed after the recap failed"
expect_eq "$(away_count "$RP")" 2 "a recap that was stopped was told all the same"
rm "$AS/refuse"

# 7. By now a second recap over the same work would have landed. Two turns on
#    there is news again — for a user who stays away. Back before the wait is
#    over, there is no absence to recap; and what that let go of does not keep
#    the next absence from its own. An Esc on the way out, read in one piece
#    with the report behind it, counts as both, and neither is typed.
expect_eq "$(away_count "$RA")" 1 "a second absence over the same work was recapped again"
away_focus "$RA" "${RA_GAINED[@]}"
for turn in 4 5; do away_say "$RA" "$turn" "show me table $turn"; done
away_focus "$RA" "${RA_LOST[@]}" "${RA_GAINED[@]}"
sleep 2.5 # the wait and the writing, had it left one behind
expect_eq "$(away_count "$RA")" 1 "a user who was back was recapped"
away_focus "$RA" 1b "${RA_LOST[@]}"
poll 10 away_counts "$RA" 2 || fail "the next absence got no recap"
away_next="$(wait_pane 5 "$RA" -F "“show me table 5”")" || fail "the second recap does not tell the newer work"
expect_has "$away_next" -E '^❯$' "a focus report was typed into the composer"

# 8. Whoever leaves while /worktree makes the checkout is still away in the
#    session that comes up there, and its terminal does not say so again. A
#    slow one outlasts the wait: this checkout ends once the recap has been
#    asked for, by a session that is then gone. The one in the worktree waits
#    and asks again, over the two recaps that crossed with the conversation
#    into a file of its own.
cat >"$RA_REPO/.git/hooks/post-checkout" <<HOOK
#!/bin/sh
for _ in \$(seq 500); do
	[ -e "$AS/recap-7.json" ] && exit 0
	sleep 0.02
done
HOOK
chmod +x "$RA_REPO/.git/hooks/post-checkout"
touch "$AS/hold"
away_focus "$RP" "${RA_GAINED[@]}"
away_say "$RP" 7 "question 7"
type_text "$RP" "/worktree"
wait_for 5 "$RP" -F "Work in a separate git worktree" || fail "the palette never listed /worktree"
keys "$RP" Enter
wait_for 10 "$RP" -F "Browse worktrees" || fail "/worktree never showed its menu"
away_focus "$RP" 0d "${RA_LOST[@]}" # Enter on Continue, and gone
wait_for 15 "$RP" -S -60 -- -F "Working directory changed to" || fail "/worktree never switched"
expect_file_has "$AS/recap-7.json" -F "question 7" "no recap was asked for while the checkout was made"
wait_file 10 "$AS/recap-8.json" -F "question 7" || fail "the user who left during /worktree was not away in the worktree"
rm "$AS/hold"
wait_for 5 "$RP" -F "This is recap 8." || fail "the worktree's recap never landed"
expect_lacks "$(pane "$RP" -S -500)" -F "This is recap 7." "a recap outlived the session that asked for it"
poll 5 away_counts "$RP" 5 || fail "the worktree's file does not hold the three recaps ($(away_count "$RP") in both)"
