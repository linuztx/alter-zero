#!/usr/bin/env bash
# Phase 179 — ← for agents: a second live session while the first streams, a switch back mid-stream, both recorded

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Live sessions (docs/sessions/live-sessions.md): ← on an empty composer
# opens the Agents page, `n` starts a second session on screen while the
# first keeps streaming its reply off screen, and a digit switches back —
# a purge rebuild from the incoming session's own history, its in-flight
# reply caught up and still streaming. The phase drives exactly that:
#   1. the footer offers `← for agents` on a fresh empty composer;
#   2. session 1 starts the slow markdown tour; ← mid-turn opens the page
#      with session 1's row working, and `n` puts a NEW session on screen —
#      nothing of session 1's conversation left on it, scrollback included;
#   3. session 2 answers a turn of its own while session 1 streams on, and
#      not one row of the tour reaches its screen;
#   4. the page lists both — session 1 working, session 2 idle — and `1`
#      switches back mid-stream: session 1's prompt and the reply so far are
#      repainted, session 2's conversation is gone, and the tour streams on
#      to its summary with every block on screen exactly once;
#   5. session 2 starts another turn and the user switches away: when it
#      ends off screen a toast says so, and its row reads `finished`;
#   6. `x` on the session on screen is refused; a third, empty session is
#      opened, left, and closed with `x` from the page;
#   7. quitting stops both sessions left and prints a resume line for each,
#      and each recorded a rollout file of its own (the empty third none).
S179="${S}_livesessions"
DIR179="$(work_dir live)"
SESS179="$SMOKE_TMP/sessions179"
mkdir -p "$SESS179"
LIVE_SLOW="stream some markdown to me"
LIVE_APP="env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$SESS179 ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS ALTER_ZERO_CHUNK_DELAY_MS=${SMOKE_LIVE_CHUNK_MS:-40} $BIN_ABS"
# The pane outlives the app, to read what it prints after the restore.
launch -c "$DIR179" "$S179" 100 32 "$LIVE_APP; echo LIVE_APP_EXITED; sleep 60"

# How many rows of CONTENT carry TEXT, fixed-string.
rows_with() { printf '%s\n' "$1" | grep -cF -- "$2"; }
# pane_lacks SESSION [capture opts --] [grep opts] PATTERN — for `poll`.
pane_lacks() { ! pane_has "$@"; }

# 1. The hint, on a fresh empty composer.
fresh="$(wait_pane 5 "$S179" -F "← for agents")"
dump "a fresh session's footer offers ← for agents" "$fresh"
expect_has "$fresh" -F "← for agents" "a fresh session's footer does not offer ← for agents"

# 2. Session 1 starts the slow tour; ← mid-turn opens the page, `n` a new
#    session.
submit "$S179" "$LIVE_SLOW"
wait_for 10 "$S179" -F "esc to interrupt" || fail "session 1's turn never started"
keys "$S179" Left
page1="$(wait_pane 5 "$S179" -F "enter switch")"
dump "the Agents page over session 1's running turn" "$page1"
expect_has "$page1" -E "❯ 1\. ● $LIVE_SLOW +working [0-9]" "the page did not list session 1, on screen and working"
expect_has "$page1" -F "esc to interrupt" "opening the page hid session 1's running turn"
keys "$S179" n
wait_for 5 "$S179" -F "← for agents" || fail "n did not put a new session on screen"
second="$(pane "$S179" -S -300)"
dump "a new session on screen" "$second"
expect_lacks "$second" -F "$LIVE_SLOW" "session 1's conversation is still on the new session's screen or scrollback"

# 3. Session 2's own turn, while session 1 streams on off screen.
submit "$S179" "$USER_MSG"
wait_summaries 30 "$S179" 1 >/dev/null || fail "session 2's turn never settled"
s2turn="$(pane "$S179" -S -300)"
dump "session 2 answered its own turn" "$s2turn"
expect_has "$s2turn" -F "❯ $USER_MSG" "session 2's prompt is not on its screen"
expect_lacks "$s2turn" -F "markdown tour" "session 1's off-screen stream reached session 2's screen"
expect_lacks "$s2turn" -F "## Inline styles" "session 1's off-screen stream reached session 2's screen"

# 4. The page lists both; `1` switches back mid-stream.
keys "$S179" Left
page2="$(wait_pane 5 "$S179" -F "enter switch")"
dump "the Agents page with two sessions" "$page2"
expect_has "$page2" -E "  1\. ◯ $LIVE_SLOW +working [0-9]" "the page did not list session 1 working off screen"
expect_has "$page2" -E "❯ 2\. ● $USER_MSG +idle" "the page did not list session 2, on screen and idle"
keys "$S179" 1
wait_for 5 "$S179" -S -300 -- -F "❯ $LIVE_SLOW" || fail "1 did not switch back to session 1"
back="$(pane "$S179" -S -300)"
dump "session 1 back on screen mid-stream" "$back"
expect_has "$back" -F "esc to interrupt" "session 1's turn was not still running when it came back on screen"
expect_lacks "$back" -F "❯ $USER_MSG" "session 2's conversation is still on screen after the switch"
wait_summaries 60 "$S179" 1 -S -300 >/dev/null || fail "session 1's tour never settled after the switch back"
done1="$(pane "$S179" -S -300)"
dump "session 1's tour streamed on to its summary" "$done1"
for marker in "# A markdown tour, streamed slowly" "## Inline styles" "## Code" "### The end"; do
	expect_eq "$(rows_with "$done1" "$marker")" "1" "the switched-back tour shows '$marker' other than once"
done
expect_lacks "$done1" -F "❯ $USER_MSG" "session 2's conversation reached session 1's screen"

# 5. Session 2's next turn ends off screen: news.
keys "$S179" Left
wait_for 5 "$S179" -F "enter switch" || fail "← did not open the page the third time"
keys "$S179" 2
wait_for 5 "$S179" -S -300 -- -F "❯ $USER_MSG" || fail "2 did not switch to session 2"
submit "$S179" "$USER_MSG"
wait_for 10 "$S179" -F "esc to interrupt" || fail "session 2's second turn never started"
keys "$S179" Left
wait_for 5 "$S179" -F "enter switch" || fail "← did not open the page over session 2's turn"
keys "$S179" 1
news="$(wait_pane 60 "$S179" -F "Agent 2 finished · ← to switch")"
dump "session 2 finished off screen" "$news"
expect_has "$news" -F "Agent 2 finished · ← to switch" "session 2's turn ending off screen was not news"
keys "$S179" Left
page3="$(wait_pane 5 "$S179" -F "enter switch")"
dump "the page after session 2 finished off screen" "$page3"
expect_has "$page3" -E "❯ 1\. ● $LIVE_SLOW +idle" "session 1 should be on screen and idle"
expect_has "$page3" -E "  2\. ◯ $USER_MSG +finished" "session 2's row does not say it finished off screen"

# 6. `x` never closes the session on screen; a third, empty one is opened,
#    left, and closed from the page.
keys "$S179" x
refused="$(wait_pane 5 "$S179" -F "Switch to another agent before closing this one")"
dump "x on the session on screen" "$refused"
expect_has "$refused" -F "enter switch" "the refused x closed the page"
keys "$S179" n
wait_for 5 "$S179" -F "← for agents" || fail "n did not open a third session"
keys "$S179" Left
page4="$(wait_pane 5 "$S179" -F "enter switch")"
dump "three sessions" "$page4"
expect_has "$page4" -E "❯ 3\. ● New session +idle" "the third session's row is not on the page"
keys "$S179" 1
wait_for 5 "$S179" -S -300 -- -F "❯ $LIVE_SLOW" || fail "1 did not switch back from the empty session"
keys "$S179" Left
wait_for 5 "$S179" -F "enter switch" || fail "← did not open the page from session 1"
keys "$S179" End x
poll 5 pane_lacks "$S179" -F "New session" || fail "x did not close the third session"
closed="$(pane "$S179")"
dump "the third session closed" "$closed"
expect_lacks "$closed" -F "New session" "x did not close the third session"
expect_has "$closed" -F "enter switch" "closing a session closed the page"
keys "$S179" Escape

# 7. Quit: both stop, both hinted, both recorded.
wait_for 5 "$S179" -F "← for agents" || fail "Esc did not close the page"
keys "$S179" C-c
wait_for 6 "$S179" -F "LIVE_APP_EXITED" || fail "the app did not quit"
quit="$(pane "$S179" -S -60)"
dump "after the quit" "$quit"
expect_has "$quit" -F "Resume these sessions with:" "quitting two recorded sessions printed no plural resume hint"
rollouts="$(find "$SESS179" -type f -name 'rollout-*.jsonl')"
printf '%s\n' "$rollouts"
expect_eq "$(printf '%s\n' "$rollouts" | grep -c .)" "2" "two live sessions should have recorded two rollout files"
hinted="$(printf '%s\n' "$quit" | sed -n 's/.*--resume \([a-f0-9-]*\).*/\1/p')"
expect_eq "$(printf '%s\n' "$hinted" | grep -c .)" "2" "the hint did not name both sessions"
for id in $hinted; do
	expect_has "$rollouts" -F "$id" "the hinted id '$id' names no rollout file"
done
