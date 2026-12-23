#!/usr/bin/env bash
# Phase 205 — /recap tells where the work stands

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# the conversation recap a user asks for (docs/slash-commands/recap.md): a few
# sentences on where the work stands, written beside the composer. The offline
# demo writes one 1.2 s after it is asked. Phase 206 covers the one nobody
# asked for. Three sessions side by side:
#   RC   asks: the refusal, the strip's row and the cell in its place, one that
#        lands under Ctrl+O, one Esc stops and one the next message does, the
#        session file and --continue. The suite has the Auto recap row at never
#        (lib.sh), so what it asked for is all it may ever hold;
#   RCQ  only quits, past a SessionEnd hook that holds it up. The demo runs no
#        hooks, so this one has a provider, which it never asks anything;
#   RCV  asks in an agent's session view, which is not the conversation a
#        recap tells.
RC="${S}_recapasked" # no name the start of another: tmux takes a prefix for one
RCQ="${S}_recapquit"
RCV="${S}_recapview"
RC_GO="$SMOKE_TMP/recap.go"
RC_LIVE="Recapping the conversation… (esc to interrupt)"
RC_CWD="$(work_dir app)"

# rc_start SESSION [ENV…] — the app under ENV, its bytes recorded from the
# first in $SMOKE_TMP/SESSION.raw, its conversations in a directory of their
# own; rc_launch waits for its composer too.
rc_start() {
	local sess="$1" raw="$SMOKE_TMP/$1.raw"
	shift
	rm -f "$RC_GO"
	: >"$raw"
	launch -c "$RC_CWD" -n "$sess" 110 40 "until [ -e $RC_GO ]; do sleep 0.05; done; exec env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$SMOKE_TMP/$sess.sessions ALTER_ZERO_STARTUP_DELAY_MS=50 ALTER_ZERO_CHUNK_DELAY_MS=1 $*"
	tmux pipe-pane -t "$sess" -o "cat >> $raw"
	touch "$RC_GO"
}
rc_launch() {
	rc_start "$@"
	wait_for 10 "$1" -E '^❯' || fail "the app never came up in $1"
}
# How many recaps SESSION's file holds, whatever its screen shows.
rc_count() { cat "$SMOKE_TMP/$1.sessions"/*/*/*/rollout-*.jsonl 2>/dev/null | grep -cF '"type":"recap"'; }
rc_counts() { [ "$(rc_count "$1")" = "$2" ]; }
# How many recap cells SESSION shows, its scrollback included.
rc_cells() { pane "$1" -S -500 | grep -cE '^● Recap$'; }

rc_launch "$RC" "$BIN_ABS"
# The hook keeps what the terminal had been sent half a second into the quit.
printf '{"hooks": {"SessionEnd": [{"hooks": [{"type": "command", "command": "sleep 0.5; cp %s %s"}]}]}}\n' \
	"$SMOKE_TMP/$RCQ.raw" "$SMOKE_TMP/rc.quitting" >"$SMOKE_TMP/rc.hooks.json"
printf '[providers.stub]\nname = "Stub"\n\n[providers.stub.kwargs]\napi_base = "http://127.0.0.1:9/v1"\n' \
	>"$SMOKE_TMP/rc.providers.toml"
rc_start "$RCQ" "ALTER_ZERO_HOOKS=1 ALTER_ZERO_HOOKS_FILE=$SMOKE_TMP/rc.hooks.json ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/rc.providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in $BIN_ABS"
trust_hooks "$RCQ"
rc_launch "$RCV" "$BIN_ABS"
submit "$RCV" "launch a subagent that streams a table"

# 1. Before anything is said there is nothing to tell.
submit "$RC" "/recap"
wait_for 5 "$RC" -F "Nothing to recap" || fail "/recap on an empty conversation did not say why there is none"

# 2. Three short turns: enough for a recap nobody asked for, were the row at
#    anything but never.
for turn in 1 2 3; do
	submit "$RC" "show me table $turn"
	wait_summaries 20 "$RC" "$turn" -S -500 >/dev/null || fail "turn $turn never finished"
done

# 3. /recap: a row in the strip while it is written, the composer free, and
#    the cell where the row was, one blank row either side — once the toast of
#    step 1 is out of the way.
poll 10 eval '! pane_has "$RC" -F "Nothing to recap"' || fail "the toast never went"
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

# 4. One that lands under Ctrl+O is in the transcript there, and once in the
#    conversation on the way back.
submit "$RC" "/recap"
wait_for 5 "$RC" -F "$RC_LIVE" || fail "a second /recap showed no row"
keys "$RC" C-o
wait_for 5 "$RC" -F "T R A N S C R I P T" || fail "Ctrl+O did not open over a recap being written"
poll 10 rc_counts "$RC" 2 || fail "no recap landed under Ctrl+O"
keys "$RC" C-o
wait_for 5 "$RC" -E '^❯$' || fail "Ctrl+O did not close"
expect_eq "$(rc_cells "$RC")" 2 "the recap that landed under Ctrl+O is not in the conversation once"

# 5. Esc stops one being written, and nothing else: the next Esc is the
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

# 6. It is the user's to read, never the model's: Ctrl+D has none of it. The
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

# 7. A quit while one is being written waits for nothing.
submit "$RC" "/recap"
wait_for 5 "$RC" -F "$RC_LIVE" || fail "/recap showed no row after --continue"
submit "$RC" "/quit"
wait_gone 2 "$RC" || fail "/quit waited for the recap being written"

# 8. In an agent's session view /recap says where it works, and what was
#    typed never reaches the agent as a message.
wait_for 20 "$RCV" -F "Stream a comparison table" || fail "no agent was launched"
for rc_key in Down Down Enter; do
	keys "$RCV" "$rc_key"
	sleep 0.2
done
wait_for 10 "$RCV" -F "Compare four languages" || fail "the agent's session view did not open"
submit "$RCV" "/recap"
rc_view="$(wait_pane 5 "$RCV" -F "/recap works in the main conversation")" || fail "/recap in an agent's session did not say where it works"
dump "in an agent's session" "$rc_view"
expect_lacks "$rc_view" -E '^❯ /recap' "/recap was sent to the agent as a message"
expect_lacks "$rc_view" -F "Recapping" "/recap in an agent's session was asked for all the same"
