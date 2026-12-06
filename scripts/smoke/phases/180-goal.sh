#!/usr/bin/env bash
# Phase 180 — /goal keeps the agent working across turns

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# docs/slash-commands/goal.md. The loop lives at the boundary
# (`Session::dispatch_after_turn` starts a goal's next turn), so this phase
# drives it in the real binary over the offline demo, which plays a goal the
# way a model would: the first turn works, the loop starts the second on its
# own, and that one reports the goal met with UpdateGoal.
#   - Enter on `/goal <objective>` runs the command: a `● Goal set: …` cell
#     and no `❯ /goal …` bubble, and the footer counts the turn;
#   - the second turn starts with no key pressed, `↻ Continuing toward the
#     goal (turn 2/20)`, and its UpdateGoal stops the loop on `✔ Goal
#     achieved in 2 turns`: no third turn, no goal left in the footer;
#   - a second goal, paused mid-turn, toasts at once and lands its stop when
#     the running turn ends, with no continuation; `/goal resume` picks it up
#     on a fresh budget and Esc mid-turn pauses it again;
#   - quit and `--continue`: the goal comes back from the rollout, paused,
#     and `/goal clear` drops it.
# A long pre-stream pause gives the mid-turn keys a window to land in.
S180="${S}_goal"
GOAL_DIR="$(mktemp -d "$SMOKE_TMP/goal.XXXXXX")"
APP180="env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$GOAL_DIR ALTER_ZERO_STARTUP_DELAY_MS=1500 $BIN"
footer() { tail -n 1 <<<"$1"; }

launch "$S180" 100 45 "$APP180"
submit "$S180" "/goal make cargo test pass on this branch"
set="$(wait_pane 10 "$S180" -F "● Goal set: make cargo test pass on this branch")" ||
	fail "Enter on /goal <objective> did not set the goal"
dump "captured pane (the goal set, its first turn starting)" "$set"
expect_lacks "$set" -F "❯ /goal" "the typed /goal line was sent as a message"
expect_has "$(footer "$set")" -F "goal 1/20" "the footer does not count the goal's first turn"

continued="$(wait_pane 25 "$S180" -F "↻ Continuing toward the goal (turn 2/20)")" ||
	fail "the loop never started the goal's second turn"
dump "captured pane (the second turn, started by the loop)" "$continued"
expect_has "$(footer "$continued")" -F "goal 2/20" "the footer did not count the second turn"

achieved="$(wait_settled 25 "$S180" -F "✔ Goal achieved in 2 turns")" ||
	fail "the goal was never reported met"
dump "captured pane (the goal achieved, the loop at rest)" "$achieved"
expect_has "$achieved" -F "UpdateGoal(complete)" "the report's tool cell is missing"
expect_has "$achieved" -F "⎿  The goal is marked complete. No more goal turns will start." \
	"the report's result is missing"
expect_lacks "$achieved" -F "turn 3/20" "a third goal turn started after the goal was met"
expect_lacks "$(footer "$achieved")" -F "goal" "an achieved goal is still in the footer"
submit "$S180" "/goal status"
wait_for 5 "$S180" -F "Goal achieved in 2 turns: make cargo test pass on this branch" ||
	fail "/goal status did not say the goal was achieved"
keys "$S180" C-c
wait_gone 10 "$S180" || fail "the app did not quit on Ctrl+C"

# A second goal, paused while its first turn runs.
launch "$S180" 100 45 "$APP180"
submit "$S180" "/goal fix the flaky test"
wait_for 10 "$S180" -F "esc to interrupt" || fail "the second goal's turn never started"
submit "$S180" "/goal pause"
paused="$(wait_pane 5 "$S180" -F "Goal paused — the running turn finishes first")" ||
	fail "/goal pause mid-turn did not toast"
expect_has "$(footer "$paused")" -F "goal paused" "the footer did not show the pause at once"
stopped="$(wait_settled 25 "$S180" -F "● Goal paused · /goal resume to continue")" ||
	fail "the pause was not noted when the turn ended"
dump "captured pane (paused mid-turn, the turn over)" "$stopped"
expect_lacks "$stopped" -F "Continuing toward the goal" "a paused goal started another turn"
submit "$S180" "/goal status"
wait_for 5 "$S180" -F "Goal paused at turn 1/20: fix the flaky test — /goal resume to continue" ||
	fail "/goal status did not say the goal was paused"

submit "$S180" "/goal resume"
resumed="$(wait_pane 10 "$S180" -F "● Goal resumed (turn 2/21): fix the flaky test")" ||
	fail "/goal resume did not start the goal again on a fresh budget"
expect_has "$(footer "$resumed")" -F "goal 2/21" "the footer did not count the resumed turn"
wait_for 10 "$S180" -F "esc to interrupt" || fail "the resumed goal's turn never started"
keys "$S180" Escape
interrupted="$(wait_settled 10 "$S180" -F "● Goal paused: the turn was interrupted · /goal resume to continue")" ||
	fail "Esc on a goal turn did not pause the goal"
dump "captured pane (Esc on the resumed goal's turn)" "$interrupted"
expect_has "$(footer "$interrupted")" -F "goal paused" "the footer did not show the interrupted goal paused"
keys "$S180" C-c
wait_gone 10 "$S180" || fail "the app did not quit on Ctrl+C"

# --continue: the goal comes back from the rollout, still paused.
launch "$S180" 100 45 "$APP180 --continue"
back="$(wait_pane 10 "$S180" -F "goal paused")" || fail "the resumed session lost its goal"
dump "captured pane (the session continued)" "$back"
expect_has "$back" -F "● Goal resumed (turn 2/21): fix the flaky test" "the goal's cells were not replayed"
submit "$S180" "/goal clear"
cleared="$(wait_pane 5 "$S180" -F "● Goal cleared")" || fail "/goal clear did not drop the goal"
expect_lacks "$(footer "$cleared")" -F "goal" "a cleared goal is still in the footer"
keys "$S180" C-c
wait_gone 10 "$S180" || fail "the app did not quit on Ctrl+C"
