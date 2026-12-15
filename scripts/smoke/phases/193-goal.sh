#!/usr/bin/env bash
# Phase 193 — /goal: the argument band, a goal worked to its end, a pause, the pages, a resume
#
# `/goal` (docs/slash-commands/goal.md) sets an objective the app keeps
# working on, a turn at a time, until the model marks it achieved. In order:
#   1. `/goal ` opens the argument band below the box — clear, edit, pause,
#      resume — which typing filters and Tab completes; a control with no
#      goal set is refused with a toast;
#   2. `/goal {objective}` sets the goal and starts its continuation at
#      once: the status line hangs `⎿  Pursuing goal (…)`, the offline demo
#      marks it complete through the real tool, and no turn starts after;
#   3. a second goal, interrupted with Esc, is paused: its notice, and the
#      resting row `Goal paused (/goal resume)`;
#   4. a third objective over the paused goal asks first, Keep highlighted,
#      and Enter keeps the goal;
#   5. `/goal edit` opens the objective in a field; the saved edit keeps
#      the goal paused;
#   6. a bare `/goal` commits the summary and the commands that apply;
#   7. `--continue` brings the conversation back — nothing was typed in it
#      but `/goal` — with the goal still paused;
#   8. `/goal resume` works the goal to its end, `/goal clear` removes it,
#      and the rollout records each change;
#   9. a new session's /resume lists the conversation under the objective
#      that began it.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S193="${S}_goal"
W193="$(work_dir goal)"
# Every turn waits 1.5s before it streams: the window step 3's Esc lands in.
G193_APP="env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=1500 $BIN_ABS"
G193_FIRST="Ship the demo"
G193_SECOND="Port the parser"
G193_THIRD="Write the docs"
G193_EDITED="Port the parser today"
G193_PAUSED="Goal paused (/goal resume)"
G193_AGE='(now|[0-9]+[smhd] ago)'

g193_rollout() { find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | sort | head -1; }

launch -c "$W193" "$S193" 90 34 "$G193_APP"

# 1. The band: the four controls, filtered, completed; and a control with
# no goal refused.
type_text "$S193" "/goal "
g193_band="$(wait_pane 5 "$S193" -F "(1/4)")" || fail "/goal and a space never opened the argument band"
dump "/goal and a space — the band" "$g193_band"
expect_has "$g193_band" -E '^→ clear +Remove the goal' "clear is not first and highlighted"
expect_has "$g193_band" -E '^  edit +Change the objective' "edit is not offered"
expect_has "$g193_band" -E '^  pause +Stop starting turns for the goal' "pause is not offered"
expect_has "$g193_band" -E '^  resume +Start working on the goal again' "resume is not offered"
expect_lacks "$g193_band" -E "$FOOTER_RE" "the band did not displace the footer"
type_text "$S193" "pa"
g193_filtered="$(wait_pane 5 "$S193" -F "(1/1)")" || fail "typing pa did not filter the band"
dump "/goal pa — filtered" "$g193_filtered"
expect_has "$g193_filtered" -E '^→ pause +Stop starting turns' "the filter did not keep pause"
expect_lacks "$g193_filtered" -F "Remove the goal" "the filter kept clear"
keys "$S193" Tab
g193_tab="$(wait_pane 5 "$S193" -E '^❯ /goal pause *$')" || fail "Tab did not complete /goal pause"
dump "Tab — completed" "$g193_tab"
expect_lacks "$g193_tab" -F "(1/1)" "the band stayed open after Tab"
keys "$S193" Enter
g193_none="$(wait_pane 5 "$S193" -F "Can't pause: no goal is set")" || fail "/goal pause with no goal was not refused"
dump "/goal pause with no goal" "$g193_none"

# 2. A goal set starts its continuation; the demo completes it.
submit "$S193" "/goal $G193_FIRST"
g193_pursuing="$(wait_pane 5 "$S193" -F "⎿  Pursuing goal (")" || fail "the goal's continuation never hung its row off the status line"
dump "/goal $G193_FIRST — the continuation" "$g193_pursuing"
expect_has "$g193_pursuing" -F "● Goal active · \"$G193_FIRST\"" "setting the goal committed no notice"
expect_has "$g193_pursuing" -F "esc to interrupt" "no turn is running under the goal's row"
g193_done="$(wait_summaries 20.1 "$S193" 1 -S -60)" || fail "the goal's continuation never settled"
g193_done="$(wait_settled 10 "$S193" -S -60 -- -E "^$SUMMARY_RE")" || fail "the screen never settled after the goal was achieved"
dump "the goal achieved" "$g193_done"
expect_has "$g193_done" -F "● UpdateGoal(complete)" "the demo did not call the goal tool"
expect_has "$g193_done" -F "⎿  Goal complete · \"$G193_FIRST\"" "the tool's result does not name the goal"
expect_lacks "$g193_done" -F "Pursuing goal" "a turn started after the goal was achieved"
expect_eq "$(count_summaries "$g193_done")" "1" "a second turn ran after the goal was achieved"

# 3. A second goal (the first is achieved: no question), interrupted.
submit "$S193" "/goal $G193_SECOND"
wait_for 5 "$S193" -F "● Goal active · \"$G193_SECOND\"" || fail "a goal over an achieved one was not set at once"
wait_for 5 "$S193" -F "⎿  Pursuing goal (" || fail "the second goal's continuation never started"
keys "$S193" Escape
g193_paused="$(wait_pane 10 "$S193" -E "^  $(printf '%s' "$G193_PAUSED" | sed 's/[()]/\\&/g') *$")" || fail "Esc did not leave the goal paused at rest"
dump "Esc — the goal paused" "$g193_paused"
expect_has "$g193_paused" -F "● Goal paused · \"$G193_SECOND\"" "the interrupt committed no paused notice"

# 4. A third objective over the paused goal asks first; Keep keeps it.
submit "$S193" "/goal $G193_THIRD"
g193_replace="$(wait_pane 5 "$S193" -F "Replace goal?")" || fail "a new objective over a paused goal did not ask"
dump "/goal $G193_THIRD — the question" "$g193_replace"
expect_has "$g193_replace" -F "New objective: \"$G193_THIRD\"" "the page does not name the new objective"
expect_has "$g193_replace" -F "❯ 1. Keep current goal" "Keep is not highlighted when the page opens"
expect_has "$g193_replace" -F "2. Replace goal" "the Replace row is missing"
expect_has "$g193_replace" -F "Keep the current goal, \"$G193_SECOND\", and its usage so far." "Keep's description is missing"
keys "$S193" Enter
g193_kept="$(wait_pane 5 "$S193" -E "$FOOTER_RE")" || fail "Keep did not bring the composer back"
dump "Keep — the goal kept" "$g193_kept"
expect_lacks "$g193_kept" -F "Replace goal?" "Keep left the page open"
expect_has "$g193_kept" -F "$G193_PAUSED" "Keep changed the paused goal"

# 5. The edit page: the objective in a field, saved with the goal paused.
submit "$S193" "/goal edit"
g193_edit="$(wait_pane 5 "$S193" -F "Edit goal")" || fail "/goal edit did not open its page"
dump "/goal edit — the page" "$g193_edit"
expect_has "$g193_edit" -F "Saving keeps the goal's status and its usage so far." "the edit page's blurb is missing"
expect_has "$g193_edit" -E "^  ❯ $G193_SECOND *$" "the field does not hold the objective"
expect_has "$g193_edit" -F "enter save  esc close" "the edit page's hint is missing"
type_text "$S193" " today"
wait_for 5 "$S193" -E "^  ❯ $G193_EDITED *$" || fail "typing did not reach the field"
keys "$S193" Enter
g193_saved="$(wait_pane 5 "$S193" -F "● Goal paused · \"$G193_EDITED\"")" || fail "saving the edit committed no notice"
dump "Enter — the edit saved" "$g193_saved"
expect_lacks "$g193_saved" -F "Edit goal" "saving left the page open"
expect_has "$g193_saved" -F "$G193_PAUSED" "the edit changed the goal's status"

# 6. A bare /goal: the summary.
submit "$S193" "/goal"
g193_summary="$(wait_pane 5 "$S193" -F "Commands: /goal edit, /goal resume, /goal clear")" || fail "a bare /goal committed no summary"
dump "/goal — the summary" "$g193_summary"
expect_has "$g193_summary" -F "Tokens used:" "the summary does not say what the goal used"

# 7. Quit, then --continue: the conversation comes back, its goal paused.
keys "$S193" C-c
wait_gone 10 "$S193" || fail "the app did not quit on Ctrl+C"
launch -c "$W193" "$S193" 90 34 "$G193_APP --continue"
g193_continued="$(wait_pane 5 "$S193" -F "$G193_PAUSED")" || fail "--continue did not bring the conversation back with its goal paused"
dump "--continue — the goal paused" "$g193_continued"
expect_has "$g193_continued" -F "● Goal paused · \"$G193_EDITED\"" "--continue did not repaint the conversation"

# 8. Resume works it to its end; clear removes it.
submit "$S193" "/goal resume"
wait_for 5 "$S193" -F "● Goal active · \"$G193_EDITED\"" || fail "/goal resume committed no notice"
g193_resumed="$(wait_pane 20 "$S193" -F "⎿  Goal complete · \"$G193_EDITED\"")" || fail "the resumed goal was never achieved"
g193_resumed="$(wait_settled 10 "$S193" -E "^$SUMMARY_RE")" || fail "the screen never settled after the resumed goal was achieved"
dump "/goal resume — achieved" "$g193_resumed"
expect_lacks "$g193_resumed" -F "$G193_PAUSED" "the paused row outlived the resume"
submit "$S193" "/goal clear"
g193_cleared="$(wait_pane 5 "$S193" -F "● Goal cleared")" || fail "/goal clear committed no notice"
dump "/goal clear" "$g193_cleared"
g193_file="$(g193_rollout)"
wait_file 5 "${g193_file:-/nonexistent}" -F '"type":"goal","payload":{"goal":null}' ||
	fail "the rollout never recorded the goal cleared"
keys "$S193" C-c
wait_gone 10 "$S193" || fail "the continued app did not quit on Ctrl+C"

# 9. A new session lists the conversation under the objective that began it.
launch -c "$W193" "$S193" 90 34 "$G193_APP"
type_text "$S193" "/resume"
wait_for 5 "$S193" -F "Resume a saved chat" || fail "the palette never listed /resume"
keys "$S193" Enter
g193_listed="$(wait_pane 5 "$S193" -E "› $G193_AGE +$G193_FIRST *$")" || fail "/resume does not list the conversation /goal began"
dump "/resume — the conversation listed" "$g193_listed"
keys "$S193" Escape
tmux kill-session -t "$S193" 2>/dev/null

# Phase 193: /goal.
expect_eq "$(find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | wc -l | tr -d ' ')" "1" \
	"the conversation was recorded in more than one file"
expect_file_has "${g193_file:-/nonexistent}" -F '"type":"hook_note","payload":{"label":"Goal"' \
	"the rollout lacks the continuations' notes"
expect_file_has "${g193_file:-/nonexistent}" -F "\"objective\":\"$G193_EDITED\",\"status\":\"paused\"" \
	"the rollout lacks the edited goal, paused"
expect_file_has "${g193_file:-/nonexistent}" -F "\"objective\":\"$G193_EDITED\",\"status\":\"complete\"" \
	"the rollout lacks the goal achieved"
expect_file_lacks "${g193_file:-/nonexistent}" -F "\"objective\":\"$G193_THIRD\"" \
	"the objective Keep turned down reached the rollout"
expect_file_lacks "${g193_file:-/nonexistent}" -F '"role":"user"' \
	"a /goal command was recorded as a message of the user's"
