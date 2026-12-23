#!/usr/bin/env bash
# Phase 205 — /recap tells where the work stands, and so does a terminal left alone

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# the conversation recap (docs/slash-commands/recap.md): a few sentences on
# where the work stands, written beside the composer — for /recap, or unasked
# once the terminal has been out of focus long enough. The offline demo
# writes one 1.2 s after it is asked. Sessions side by side, since half of
# this is that nothing happens, which one can wait for while another works:
#   RC   asks for its own: the refusal, the strip's row and the cell in its
#        place, one that lands under Ctrl+O, one Esc stops and one the next
#        message does, the session file and --continue;
#   RCA  is left alone, for a second where a user's wait is half an hour, and
#        goes on in a worktree with nobody there;
#   RCO  is left alone too, with the Auto recap row at never;
#   RCQ  only quits, past a SessionEnd hook that holds it up. The demo runs no
#        hooks, so this one has a provider, which it never asks anything.
RC="${S}_recap"
RCA="${S}_recapaway"
RCO="${S}_recapoff"
RCQ="${S}_recapquit"
RC_GO="$SMOKE_TMP/recap.go"
RC_LIVE="Recapping the conversation… (esc to interrupt)"
RC_LOST=(1b 5b 4f)   # what a terminal sends as it loses the focus: ESC [ O
RC_GAINED=(1b 5b 49) # …and as it gets it back: ESC [ I
RC_REPO="$(work_dir app)"
git -C "$RC_REPO" init -q
git -C "$RC_REPO" -c user.name="Smoke Test" -c user.email="smoke@example.invalid" \
	commit -q --allow-empty -m "Fixture"

# rc_start SESSION [ENV…] — the app under ENV, its bytes recorded from the
# first in $SMOKE_TMP/SESSION.raw, its conversation in a directory of its own;
# rc_launch waits for its composer too.
rc_start() {
	local sess="$1" raw="$SMOKE_TMP/$1.raw"
	shift
	rm -f "$RC_GO"
	: >"$raw"
	launch -c "$RC_REPO" -n "$sess" 110 40 "until [ -e $RC_GO ]; do sleep 0.05; done; exec env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$SMOKE_TMP/$sess.sessions ALTER_ZERO_STARTUP_DELAY_MS=50 ALTER_ZERO_CHUNK_DELAY_MS=1 ALTER_ZERO_AUTO_RECAP_SECS=1 $*"
	tmux pipe-pane -t "$sess" -o "cat >> $raw"
	touch "$RC_GO"
}
rc_launch() {
	rc_start "$@"
	wait_for 10 "$1" -E '^❯' || fail "the app never came up in $1"
}
rc_focus() { tmux send-keys -t "$1" -H "${@:2}"; }
# How many recaps SESSION's file holds, whatever its screen shows.
rc_count() { cat "$SMOKE_TMP/$1.sessions"/*/*/*/rollout-*.jsonl 2>/dev/null | grep -cF '"type":"recap"'; }
rc_counts() { [ "$(rc_count "$1")" = "$2" ]; }
# How many turns SESSION's file holds to their end.
rc_turns() { [ "$(cat "$SMOKE_TMP/$1.sessions"/*/*/*/rollout-*.jsonl | grep -cF '"type":"summary"')" = "$2" ]; }
# How many recap cells SESSION shows, its scrollback included.
rc_cells() { pane "$1" -S -500 | grep -cE '^● Recap$'; }

rc_launch "$RC" "$BIN_ABS"
rc_launch "$RCA" "$BIN_ABS"
rc_launch "$RCO" "ALTER_ZERO_AUTO_RECAP_SECS=0 $BIN_ABS"
# The hook keeps what the terminal had been sent half a second into the quit.
printf '{"hooks": {"SessionEnd": [{"hooks": [{"type": "command", "command": "sleep 0.5; cp %s %s"}]}]}}\n' \
	"$SMOKE_TMP/$RCQ.raw" "$SMOKE_TMP/rc.quitting" >"$SMOKE_TMP/rc.hooks.json"
printf '[providers.stub]\nname = "Stub"\n\n[providers.stub.kwargs]\napi_base = "http://127.0.0.1:9/v1"\n' \
	>"$SMOKE_TMP/rc.providers.toml"
rc_start "$RCQ" "ALTER_ZERO_HOOKS=1 ALTER_ZERO_HOOKS_FILE=$SMOKE_TMP/rc.hooks.json ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/rc.providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in $BIN_ABS"
trust_hooks "$RCQ"

# 1. Before anything is said there is nothing to tell.
submit "$RC" "/recap"
wait_for 5 "$RC" -F "Nothing to recap" || fail "/recap on an empty conversation did not say why there is none"

# 2. Three short turns each: what a conversation has before it is recapped
#    unasked.
for turn in 1 2 3; do
	for sess in "$RC" "$RCA" "$RCO"; do submit "$sess" "show me table $turn"; done
	for sess in "$RC" "$RCA" "$RCO"; do
		wait_summaries 20 "$sess" "$turn" -S -500 >/dev/null || fail "turn $turn never finished in $sess"
	done
done

# 3. Out of focus, the wait runs and the recap lands — with nothing on
#    screen before it, not even a row that says it is being written. Its file
#    is no newer for it: --continue takes the newest, and that is whichever
#    conversation the user went to work in.
poll 5 rc_turns "$RCA" 3 || fail "the three turns are not in the session file"
touch "$SMOKE_TMP/rc.left"
rc_focus "$RCA" "${RC_LOST[@]}"
rc_focus "$RCO" "${RC_LOST[@]}"
rc_alone="$(wait_pane 10 "$RCA" -E '^● Recap$')" || fail "the terminal left alone never got its recap"
dump "left alone" "$rc_alone"
expect_has "$rc_alone" -F "Your last message, “show me table 3”," "the recap does not tell the conversation"
expect_file_lacks "$SMOKE_TMP/$RCA.raw" -aF "Recapping" "a recap nobody asked for showed that it was being written"
poll 5 rc_counts "$RCA" 1 || fail "the recap nobody asked for is not in the session file"
rc_newer() { [ -n "$(find "$SMOKE_TMP/$RCA.sessions" -name 'rollout-*.jsonl' -newer "$SMOKE_TMP/rc.left")" ]; }
poll 5 eval '! rc_newer' || fail "a recap nobody asked for made its conversation the newest"
# Back, and away again over the same work: nothing new to say, which the
# next section is time enough to find out.
rc_focus "$RCA" "${RC_GAINED[@]}"
rc_focus "$RCA" "${RC_LOST[@]}"

# 4. /recap: a row in the strip while it is written, the composer free, and
#    the cell where the row was, one blank row either side.
submit "$RC" "/recap"
rc_row="$(wait_pane 5 "$RC" -F "$RC_LIVE")" || fail "/recap showed no row while the recap was being written"
dump "being written" "$rc_row"
type_text "$RC" "a draft"
rc_cell="$(wait_pane 10 "$RC" -E '^● Recap$')" || fail "/recap wrote no recap"
dump "written" "$rc_cell"
expect_lacks "$rc_cell" -F "Recapping" "the strip kept its row beside the finished recap"
expect_has "$rc_cell" -E '^❯ a draft$' "the draft typed meanwhile was lost"
expect_eq "$(grep -A7 -E '^● Recap$' <<<"$rc_cell")" "● Recap
  ⎿  You are trying Alter Zero offline, where every reply is scripted. Your last message, “show me table 3”,
     has its reply.
     Next: Run /login, then /model, to work with a real model.

$(printf '─%.0s' $(seq 110))
❯ a draft
$(printf '─%.0s' $(seq 110))" "the recap's cell is not what stands above the composer"
keys "$RC" C-c # clears the draft

# 5. One that lands under Ctrl+O is in the transcript there, and once in the
#    conversation on the way back.
submit "$RC" "/recap"
wait_for 5 "$RC" -F "$RC_LIVE" || fail "a second /recap showed no row"
keys "$RC" C-o
wait_for 5 "$RC" -F "T R A N S C R I P T" || fail "Ctrl+O did not open over a recap being written"
poll 10 rc_counts "$RC" 2 || fail "no recap landed under Ctrl+O"
keys "$RC" C-o
wait_for 5 "$RC" -E '^❯$' || fail "Ctrl+O did not close"
expect_eq "$(rc_cells "$RC")" 2 "the recap that landed under Ctrl+O is not in the conversation once"

# 6. Esc stops one being written, and nothing else: the next Esc is the
#    composer's again. A message sent meanwhile stops one too.
submit "$RC" "/recap"
wait_for 5 "$RC" -F "$RC_LIVE" || fail "a third /recap showed no row"
keys "$RC" Escape
poll 5 eval '! pane_has "$RC" -F "Recapping"' || fail "Esc left the recap being written"
expect_lacks "$(pane "$RC")" -F "Esc again to edit" "the Esc that stopped the recap primed the backtrack too"
submit "$RC" "/recap"
wait_for 5 "$RC" -F "$RC_LIVE" || fail "/recap after Esc showed no row"
submit "$RC" "show me table 4"
wait_summaries 20 "$RC" 4 -S -500 >/dev/null || fail "the message sent over a recap never got its reply"
expect_lacks "$(pane "$RC")" -F "Recapping" "the recap's row outlived the message sent over it"

# 7. By now a second recap over the same work would have landed, and one with
#    the row at never. The command is there either way.
expect_eq "$(rc_count "$RCA")" 1 "a second absence over the same work was recapped again"
expect_eq "$(rc_count "$RCO")" 0 "the terminal left alone was recapped with the Auto recap row at never"
submit "$RCO" "/recap"
wait_for 10 "$RCO" -E '^● Recap$' || fail "/recap wrote no recap with the Auto recap row at never"

# 8. Two turns on there is news again — for a user who stays away. Back
#    before the wait is over, or typing in a terminal that never said it has
#    the focus, there is no absence to recap; and what those two let go of
#    does not keep the next absence from its own.
for turn in 4 5; do
	submit "$RCA" "show me table $turn"
	wait_summaries 20 "$RCA" "$turn" -S -500 >/dev/null || fail "turn $turn never finished in $RCA"
done
rc_focus "$RCA" "${RC_LOST[@]}"
rc_focus "$RCA" "${RC_GAINED[@]}"
rc_focus "$RCA" "${RC_LOST[@]}"
type_text "$RCA" "x"
sleep 2.5 # the wait and the writing, had either of them left one behind
expect_eq "$(rc_count "$RCA")" 1 "a user who was back was recapped"
keys "$RCA" BSpace
# An Esc on the way out, read in one piece with the report behind it: both
# count, and neither is typed.
rc_focus "$RCA" 1b "${RC_LOST[@]}"
poll 10 rc_counts "$RCA" 2 || fail "the next absence got no recap"
rc_next="$(wait_pane 5 "$RCA" -F "“show me table 5”")" || fail "the second recap does not tell the newer work"
expect_has "$rc_next" -E '^❯$' "a focus report was typed into the composer"

# 9. Whoever leaves while /worktree makes the checkout is still away in the
#    session that comes up there, and its terminal does not say so again.
#    The recap it owes is looked for at the end.
for turn in 6 7; do
	submit "$RCA" "show me table $turn"
	wait_summaries 20 "$RCA" "$turn" -S -500 >/dev/null || fail "turn $turn never finished in $RCA"
done
type_text "$RCA" "/worktree"
wait_for 5 "$RCA" -F "Work in a separate git worktree" || fail "the palette never listed /worktree"
keys "$RCA" Enter
wait_for 10 "$RCA" -F "Browse worktrees" || fail "/worktree never showed its menu"
rc_focus "$RCA" 0d "${RC_LOST[@]}" # Enter on Continue, and gone
wait_for 15 "$RCA" -S -60 -- -F "Working directory changed to" || fail "/worktree never switched"

# 10. It is the user's to read, never the model's: Ctrl+D has none of it. The
#     two that landed are in the session file and come back with it; the ones
#     that were stopped are nowhere.
keys "$RC" C-d
wait_for 5 "$RC" -F "C O N T E X T" || fail "Ctrl+D did not open"
rc_context="$(tmux capture-pane -t "$RC" -p)"
expect_lacks "$rc_context" -F "every reply is scripted" "a recap is in the model's context"
keys "$RC" C-d
wait_for 5 "$RC" -E '^❯$' || fail "Ctrl+D did not close"
expect_eq "$(rc_count "$RC")" 2 "the session file does not hold the recaps that landed, once each"
expect_file_has "$SMOKE_TMP/$RC.raw" -aF $'\e[?1004h' "the app never asked for focus reports"
expect_file_lacks "$SMOKE_TMP/$RC.raw" -aF $'\e[?1004l' "the focus reports were turned off early"
submit "$RC" "/quit"
wait_gone 5 "$RC" || fail "the app did not exit on /quit"
expect_file_has "$SMOKE_TMP/$RC.raw" -aF $'\e[?1004l' "the quit left the terminal reporting its focus"
# It turns them off before anything else it does. Nothing reads the terminal
# from there on, and the report of a window switched to while a hook holds
# the quit would be typed into the shell.
submit "$RCQ" "/quit"
wait_gone 5 "$RCQ" || fail "the app did not exit on /quit past its SessionEnd hook"
expect_file_has "$SMOKE_TMP/rc.quitting" -aF $'\e[?1004h' "the SessionEnd hook kept nothing of what the terminal was sent"
expect_file_has "$SMOKE_TMP/rc.quitting" -aF $'\e[?1004l' "a quit held up by a hook left the terminal reporting its focus meanwhile"
rc_launch "$RC" "$BIN_ABS --continue"
rc_back="$(wait_pane 10 "$RC" -S -500 -- -E '^● Recap$')" || fail "--continue brought no recap back"
expect_eq "$(grep -cE '^● Recap$' <<<"$rc_back")" 2 "--continue did not bring both recaps back"

# 11. A quit while one is being written waits for nothing.
submit "$RC" "/recap"
wait_for 5 "$RC" -F "$RC_LIVE" || fail "/recap showed no row after --continue"
submit "$RC" "/quit"
wait_gone 2 "$RC" || fail "/quit waited for the recap being written"

# 12. The two the conversation had crossed with it, in a file of its own, and
#     the worktree's session wrote the third.
poll 10 rc_counts "$RCA" 5 || fail "the user who left during /worktree was not away in the worktree ($(rc_count "$RCA") recaps)"
wait_for 5 "$RCA" -F "“show me table 7”" || fail "the worktree's recap does not tell the newest work"
