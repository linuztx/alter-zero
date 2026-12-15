#!/usr/bin/env bash
# Phase 193 — /goal: its list, a goal turn to its end, pause, edit, replace, clear and resume
#
# `/goal` (docs/slash-commands/goal.md) gives the session one objective the
# agent keeps working on, turn after turn. Offline, a goal turn reads a file
# and completes the goal through the real `update_goal` executor. In order:
#   1. `/goal ` turns the palette into the goal's list — clear, edit, pause,
#      resume, nothing highlighted — and a typed word filters it and
#      highlights what is left; with no goal, `/goal` toasts how to set one;
#   2. `/goal <objective>` sets the goal and starts a goal turn at once; its
#      `UpdateGoal(complete)` cell leaves `Goal achieved` in the footer, and
#      no goal turn follows it;
#   3. `/goal resume` makes the goal active and starts another goal turn,
#      and Esc on that turn pauses the goal;
#   4. `/goal edit` opens the edit page over the objective, and Enter saves
#      what was typed;
#   5. a new objective over the paused goal asks `Replace goal?`, the safe
#      answer first, and Enter on it keeps the goal;
#   6. `/goal clear` clears it, and the rollout holds every change, the
#      clear as a null goal;
#   7. a conversation that ended with its goal active comes back paused.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S193="${S}_goal"
W193="$(work_dir goal)"
G193_OBJECTIVE="make about.py print its author"
G193_EDITED="$G193_OBJECTIVE and its home page"
G193_ACHIEVED='^  ◆ dummy_model_name · Goal achieved \([0-9]+s\)'
G193_PAUSED='^  ◆ dummy_model_name · Goal paused \(/goal resume\)'

# The one rollout this directory's conversation records.
g193_rollout() { find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | sort | tail -1; }

launch -c "$W193" "$S193" 90 30 "$APP_ABS"

# 1. The list, then its filter; then the bare command with no goal set.
type_text "$S193" "/goal "
g193_list="$(wait_pane 5 "$S193" -F "Resume work toward the goal")" ||
	fail "'/goal ' never listed the goal's controls"
dump "'/goal ' — the list" "$g193_list"
expect_has "$g193_list" -E '^  clear +Clear the goal$' "the list has no clear row"
expect_has "$g193_list" -E "^  edit +Edit the goal's objective$" "the list has no edit row"
expect_has "$g193_list" -E '^  pause +Pause work toward the goal$' "the list has no pause row"
expect_has "$g193_list" -E '^  resume +Resume work toward the goal$' "the list has no resume row"
expect_lacks "$g193_list" -E '^→ ' "the list opened with a row highlighted"
type_text "$S193" "p"
g193_filtered="$(wait_pane 5 "$S193" -E '^→ pause +Pause work toward the goal$')" ||
	fail "typing 'p' did not narrow the list to pause, highlighted"
dump "'/goal p' — filtered" "$g193_filtered"
expect_lacks "$g193_filtered" -F "Clear the goal" "the filter kept a row 'p' does not start"
keys "$S193" C-u
wait_for 5 "$S193" -E '^❯ *$' || fail "Ctrl+U did not empty the draft"
submit "$S193" "/goal"
g193_unset="$(wait_pane 5 "$S193" -F "No goal is set — /goal <objective> to set one")" ||
	fail "'/goal' with no goal did not say how to set one"
dump "'/goal' with no goal" "$g193_unset"

# 2. A goal set while idle starts a goal turn, which ends on the goal achieved.
submit "$S193" "/goal $G193_OBJECTIVE"
wait_for 5 "$S193" -F "● Goal set: $G193_OBJECTIVE" || fail "setting the goal said nothing"
g193_done="$(wait_summaries 30 "$S193" 1 -S -60)" || fail "the goal turn never settled"
dump "the goal turn, settled" "$g193_done"
expect_has "$g193_done" -F "● Read(about.py)" "the goal turn did not check the file first"
expect_has "$g193_done" -F "● UpdateGoal(complete)" "the goal turn did not call update_goal"
expect_has "$g193_done" -F "⎿  Goal complete" "the update_goal cell does not say how the goal stands"
expect_has "$g193_done" -E "$G193_ACHIEVED" "the footer does not say the goal was achieved"
# No goal turn follows an achieved goal: by the time the summary below is on
# screen, one would already be running.
submit "$S193" "/goal"
g193_summary="$(wait_pane 5 "$S193" -F "Commands: /goal edit, /goal clear")" ||
	fail "'/goal' did not show the goal"
dump "'/goal' — the achieved goal" "$g193_summary"
expect_has "$g193_summary" -F "Status: complete" "the summary does not say the goal is complete"
expect_has "$g193_summary" -F "Objective: $G193_OBJECTIVE" "the summary does not name the objective"
expect_lacks "$g193_summary" -F "esc to interrupt" "a goal turn followed the achieved goal"
expect_eq "$(count_summaries "$(pane "$S193" -S -80)")" "1" "more than one turn ran"

# 3. Resumed, the goal turns again; Esc on that turn pauses it.
submit "$S193" "/goal resume"
wait_for 5 "$S193" -F "● Goal resumed" || fail "'/goal resume' said nothing"
wait_for 10 "$S193" -F "esc to interrupt" || fail "resuming the goal started no goal turn"
keys "$S193" Escape
g193_paused="$(wait_pane 10 "$S193" -E "$G193_PAUSED")" || fail "Esc on the goal turn did not pause the goal"
dump "Esc on the goal turn" "$g193_paused"
expect_has "$g193_paused" -F "● Goal paused" "the pause was not said where it happened"
expect_lacks "$g193_paused" -F "esc to interrupt" "the turn kept running after Esc"

# 4. The edit page, extended and saved.
submit "$S193" "/goal edit"
g193_edit="$(wait_pane 5 "$S193" -F "enter save  shift+enter newline  esc back")" ||
	fail "'/goal edit' did not open the edit page"
dump "the edit page" "$g193_edit"
expect_has "$g193_edit" -E '^  Edit goal$' "the edit page has no title"
expect_has "$g193_edit" -F "❯ $G193_OBJECTIVE" "the edit page is not prefilled with the objective"
type_text "$S193" " and its home page"
wait_for 5 "$S193" -F "❯ $G193_EDITED" || fail "the typed text did not reach the field"
keys "$S193" Enter
g193_edited="$(wait_pane 5 "$S193" -F "● Goal updated: $G193_EDITED")" || fail "saving the edit said nothing"
dump "the edit saved" "$g193_edited"
expect_has "$g193_edited" -E "$G193_PAUSED" "an edit of a paused goal changed its status"

# 5. A new objective over an unfinished goal asks first; the safe answer keeps it.
submit "$S193" "/goal write the docs"
g193_replace="$(wait_pane 5 "$S193" -F "Replace goal?")" || fail "a new objective over a paused goal did not ask"
dump "Replace goal?" "$g193_replace"
expect_has "$g193_replace" -F "New objective: write the docs" "the question does not name the new objective"
expect_has "$g193_replace" -F "❯ 1. Cancel" "the safe answer is not first and highlighted"
expect_has "$g193_replace" -F "2. Replace current goal" "the replace answer is missing"
keys "$S193" Enter
g193_kept="$(wait_pane 5 "$S193" -E "$FOOTER_RE")" || fail "Cancel did not bring the composer back"
expect_lacks "$g193_kept" -F "Replace goal?" "Cancel left the question open"
expect_lacks "$g193_kept" -F "Goal set: write the docs" "Cancel replaced the goal"
expect_has "$g193_kept" -E "$G193_PAUSED" "Cancel changed the goal"

# 6. Cleared: the footer drops it, and the rollout kept every change.
submit "$S193" "/goal clear"
g193_cleared="$(wait_pane 5 "$S193" -F "● Goal cleared")" || fail "'/goal clear' said nothing"
dump "the goal cleared" "$g193_cleared"
expect_has "$g193_cleared" -E '^  ◆ dummy_model_name *$' "the footer still shows a goal"
G193_FILE="$(g193_rollout)"
[ -n "$G193_FILE" ] || fail "the conversation recorded no rollout"
wait_file 5 "$G193_FILE" -F '"type":"goal","payload":{"goal":null}' ||
	fail "the rollout did not record the clear as a null goal"
expect_file_has "$G193_FILE" -F '"status":"complete"' "the rollout did not record the goal achieved"
expect_file_has "$G193_FILE" -F '"status":"paused"' "the rollout did not record the goal paused"
expect_file_has "$G193_FILE" -F "\"objective\":\"$G193_EDITED\"" "the rollout did not record the edit"

# 7. Left mid-goal-turn — the goal active — it comes back paused, so
# reopening a conversation never spends tokens on its own.
submit "$S193" "/goal $G193_OBJECTIVE"
wait_for 10 "$S193" -F "esc to interrupt" || fail "the new goal started no goal turn"
wait_file 5 "$G193_FILE" -F '"status":"active"' || fail "the rollout did not record the goal active"
tmux kill-session -t "$S193" 2>/dev/null
launch -c "$W193" "$S193" 90 30 "$APP_ABS --continue"
g193_back="$(wait_pane 10 "$S193" -E "$G193_PAUSED")" ||
	fail "a conversation left with its goal active did not come back paused"
dump "--continue after a goal turn was cut off" "$g193_back"
expect_lacks "$g193_back" -F "esc to interrupt" "reopening the conversation started a goal turn"
tmux kill-session -t "$S193" 2>/dev/null
