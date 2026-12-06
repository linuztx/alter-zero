#!/usr/bin/env bash
# Phase 180 — /goal: the agent keeps working toward an objective across turns
#
# docs/slash-commands/goal.md. The offline demo answers a goal turn by the
# counter its prompt opens with: the first turn works, a later one reports
# the goal achieved with UpdateGoal(complete), and an objective that says
# "blocked" is reported blocked. Each call is answered by the real updategoal
# executor against the goal the boundary last synced to the tool, so a goal
# the boundary never synced fails here: the call resolves red, the app
# mirrors nothing, and the goal never ends. Four sessions, side by side:
#   1. /goal <objective> sets the goal and its first turn starts at once, with
#      no message of the user's; when it ends, the second starts on its own
#      and the footer counts it; the agent's call ends the goal — achieved,
#      in the footer too — and no third turn starts;
#   2. Esc on a goal turn pauses the goal, nothing starts behind it, and
#      /goal resume continues it to the end;
#   3. an objective the agent cannot move is reported blocked, and the goal
#      waits there;
#   4. /goal pause while a goal turn runs applies at once — a toast, the
#      footer — and notes the pause when the turn ends, with nothing started
#      behind it; quit, and --continue brings the goal back paused, its notes
#      replayed, with no reload note on top and no turn of its own; /goal
#      clear then drops it.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S180="${S}_goal"
S180P="${S}_goalpause"
S180B="${S}_goalblocked"
S180C="${S}_goalcontinue"
G180_OBJECTIVE="Tidy the demo project"
# Its own directory, so --continue there picks its conversation and no
# other's, and a longer pause before the demo streams, so a command typed
# once the goal turn is up lands while it still runs.
G180C_DIR="$(work_dir goalcontinue)"
G180C_APP="env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=2500 $BIN_ABS"

# In a short working directory, so the footer's tail — where the goal's
# segment sits — is never cut by a long checkout path (lib.sh work_dir).
launch -c "$(work_dir)" "$S180" 100 30 "$APP_ABS"
launch -c "$(work_dir)" "$S180P" 100 30 "$APP_ABS"
launch -c "$(work_dir)" "$S180B" 100 30 "$APP_ABS"
launch -c "$G180C_DIR" "$S180C" 100 30 "$G180C_APP"
submit "$S180" "/goal $G180_OBJECTIVE"
submit "$S180B" "/goal Ship the release, which is blocked on a signing key"

# ---------------------------------------------------------------------------
# 1. Set, continued on its own, achieved.
# ---------------------------------------------------------------------------
g180_set="$(wait_pane 10 "$S180" -F "◎ Goal set · 20 turns: $G180_OBJECTIVE")" ||
	fail "/goal never recorded the goal it set"
# Turn 2 opens on its own note while it runs: read the footer from that
# frame, the goal's turn counted, before the turn ends.
g180_turn2="$(wait_pane 30 "$S180" -F "◎ Goal turn 2 of 20")" ||
	fail "the goal's second turn never started on its own"
g180_footer2="$(wait_pane 10 "$S180" -F "goal 2/20")" ||
	fail "the footer never counted the goal's second turn (goal 2/20)"
g180_done="$(wait_pane 30 "$S180" -S -200 -- -F "◎ Goal achieved · 2 turns")" ||
	fail "the agent's UpdateGoal(complete) never ended the goal"
g180_rest="$(wait_settled 10 "$S180" -F "goal achieved")" ||
	fail "the footer never showed the goal achieved"
g180_all="$(pane "$S180" -S -200)"
# The bare command reports where the goal stands, in a toast.
type_text "$S180" "/goal"
g180_palette="$(wait_pane 5 "$S180" -F "/goal")"
keys "$S180" Escape
keys "$S180" Enter
g180_status="$(wait_pane 5 "$S180" -F "Goal achieved · 2 of 20 turns")" ||
	fail "/goal alone never toasted the achieved goal's status"
dump "the achieved goal (with scrollback)" "$(grep -v '^$' <<<"$g180_all" | tail -40)"
dump "the footer while turn 2 ran" "$(grep -v '^$' <<<"$g180_footer2" | tail -4)"
dump "the status toast" "$(grep -v '^$' <<<"$g180_status" | tail -6)"
note "set, continued on its own, achieved"
expect_has "$g180_set" -F "◎ Goal set · 20 turns: $G180_OBJECTIVE" "the set note is missing"
expect_lacks "$g180_turn2" -F "❯ /goal" "the /goal command was sent to the agent as a message"
expect_has "$g180_done" -F "UpdateGoal(complete)" "the goal's last turn never called UpdateGoal(complete)"
expect_has "$g180_done" -F "Goal marked complete" "the call's cell lacks the executor's answer (it resolved red?)"
expect_lacks "$g180_all" -F "◎ Goal turn 3 of 20" "a third goal turn started after the goal was achieved"
expect_lacks "$g180_all" -F "No goal is set" "the tool answered from a registry the boundary never synced"
expect_has "$g180_rest" -F "goal achieved" "the footer does not end in the achieved goal"
expect_lacks "$g180_rest" -F "esc to interrupt" "a turn is still running after the goal was achieved"
[ -n "$g180_palette" ] || fail "typing /goal showed nothing"

# ---------------------------------------------------------------------------
# 2. Esc pauses; /goal resume continues.
# ---------------------------------------------------------------------------
# Set only now, so its first turn is running when the Esc lands — once the
# status line is up. One Esc: in a conversation the goal started, with no
# message of the user's to rewind to, a second on the idle composer quits
# (docs/input/backtrack.md).
submit "$S180P" "/goal $G180_OBJECTIVE"
wait_for 15 "$S180P" -F "esc to interrupt" ||
	fail "the paused session's first goal turn never started"
keys "$S180P" Escape
g180_paused="$(wait_settled 15 "$S180P" -F "◎ Goal paused · interrupted")" ||
	fail "Esc on a goal turn never paused the goal"
expect_has "$g180_paused" -F "/goal resume continues it" "the pause note does not say how to continue"
expect_has "$g180_paused" -F "goal paused" "the footer does not show the paused goal"
expect_lacks "$g180_paused" -F "◎ Goal turn 2 of 20" "a goal turn started behind the Esc"
expect_lacks "$g180_paused" -F "esc to interrupt" "a turn is running after the goal paused"
submit "$S180P" "/goal resume"
g180_resumed="$(wait_pane 30 "$S180P" -S -200 -- -F "◎ Goal achieved · 2 turns")" ||
	fail "the resumed goal never ran to its end"
dump "Esc, then /goal resume (with scrollback)" "$(grep -v '^$' <<<"$g180_resumed" | tail -30)"
note "Esc pauses, /goal resume continues"
expect_has "$g180_resumed" -F "◎ Goal resumed" "/goal resume left no note"
expect_has "$g180_resumed" -F "◎ Goal turn 2 of 20" "the resumed goal's next turn never started"

# ---------------------------------------------------------------------------
# 3. Blocked.
# ---------------------------------------------------------------------------
g180_blocked="$(wait_settled 30 "$S180B" -F "◎ Goal blocked · needs your input")" ||
	fail "the agent's UpdateGoal(blocked) never stopped the goal"
dump "the blocked goal" "$(grep -v '^$' <<<"$g180_blocked" | tail -20)"
note "an objective the agent cannot move is reported blocked"
expect_has "$g180_blocked" -F "UpdateGoal(blocked)" "the blocked turn never called UpdateGoal(blocked)"
expect_has "$g180_blocked" -F "/goal resume retries it" "the blocked note does not say how to retry"
expect_has "$g180_blocked" -F "goal blocked" "the footer does not show the blocked goal"
expect_lacks "$g180_blocked" -F "◎ Goal turn 2 of 20" "a goal turn started after the goal was blocked"

# ---------------------------------------------------------------------------
# 4. /goal pause mid-turn; quit; --continue; /goal clear.
# ---------------------------------------------------------------------------
submit "$S180C" "/goal $G180_OBJECTIVE"
wait_for 15 "$S180C" -F "esc to interrupt" ||
	fail "the continued session's first goal turn never started"
submit "$S180C" "/goal pause"
g180_pausing="$(wait_pane 5 "$S180C" -F "Goal paused — this turn finishes, and no other starts.")" ||
	fail "/goal pause on a running goal turn never toasted"
expect_has "$g180_pausing" -F "esc to interrupt" "the pause did not land while the goal turn ran"
expect_has "$g180_pausing" -F "goal paused" "the footer did not show the pause at once"
g180_held="$(wait_settled 30 "$S180C" -F "◎ Goal paused — /goal resume continues it")" ||
	fail "the mid-turn pause never noted itself when the turn ended"
dump "/goal pause mid-turn, once the turn ended" "$(grep -v '^$' <<<"$g180_held" | tail -20)"
note "/goal pause mid-turn lets the turn finish and starts none behind it"
expect_lacks "$g180_held" -F "◎ Goal turn 2 of 20" "a goal turn started after /goal pause"
expect_lacks "$g180_held" -F "esc to interrupt" "a turn is running after the goal paused"
# One Ctrl+C on the idle composer quits; the conversation is on disk.
keys "$S180C" C-c
wait_gone 10 "$S180C" || fail "Ctrl+C on the idle composer never quit"
launch -c "$G180C_DIR" "$S180C" 100 30 "$APP_ABS --continue"
g180_restored="$(wait_pane 5 "$S180C" -F "Paused goal restored — /goal resume continues it")" ||
	fail "--continue never said the goal came back paused"
g180_back="$(wait_settled 10 "$S180C" -F "goal paused")" ||
	fail "the footer never showed the restored goal paused"
g180_replayed="$(pane "$S180C" -S -200)"
dump "--continue (with scrollback)" "$(grep -v '^$' <<<"$g180_replayed" | tail -30)"
note "--continue brings the goal back paused"
expect_has "$g180_replayed" -F "◎ Goal set · 20 turns: $G180_OBJECTIVE" "the conversation came back without its goal's set note"
expect_has "$g180_replayed" -F "◎ Goal paused — /goal resume continues it" "the conversation came back without its pause note"
expect_lacks "$g180_replayed" -F "the conversation was reloaded" "the reload noted a pause on a goal that was paused already"
expect_lacks "$g180_replayed" -F "❯ /goal" "a /goal command was sent to the agent as a message"
expect_lacks "$g180_back" -F "esc to interrupt" "a turn started on its own after --continue"
[ -n "$g180_restored" ] || fail "the restore toast was empty"
submit "$S180C" "/goal clear"
g180_cleared="$(wait_settled 10 "$S180C" -F "◎ Goal cleared")" ||
	fail "/goal clear never cleared the restored goal"
dump "/goal clear" "$(grep -v '^$' <<<"$g180_cleared" | tail -8)"
note "/goal clear drops the restored goal"
expect_lacks "$g180_cleared" -F "goal paused" "the footer still shows the goal after /goal clear"
expect_lacks "$g180_cleared" -F "esc to interrupt" "/goal clear started a turn"

tmux kill-session -t "$S180" 2>/dev/null
tmux kill-session -t "$S180P" 2>/dev/null
tmux kill-session -t "$S180B" 2>/dev/null
tmux kill-session -t "$S180C" 2>/dev/null
smoke_finish
