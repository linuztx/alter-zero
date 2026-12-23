#!/usr/bin/env bash
# Phase 193 — /goal completion, editing, interrupt, resume and clear
#
# Exercise the composer and saved goal with the offline demo. Phase 194
# separately drives the real tool loop. See docs/slash-commands/goal.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S193="${S}_goal"
WORK="$(work_dir)"
GOAL_APP="env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=2500 ALTER_ZERO_CHUNK_DELAY_MS=1 $BIN_ABS"
launch -c "$WORK" "$S193" 100 30 "$GOAL_APP"

# Tab fills the command, then its argument. Enter on the uncompleted
# draft reads the literal input, even when clear is highlighted.
type_text "$S193" /go
wait_for 5 "$S193" -E "${PALETTE_ROW}goal " || fail "the palette lacks /goal"
keys "$S193" Tab
choices="$(wait_pane 5 "$S193" -E '^→ clear$')" || fail "Tab on /go did not open the goal controls"
dump "Tab on /go" "$choices"
for choice in edit pause resume; do
	expect_has "$choices" -E "^  $choice$" "the control list lacks $choice"
done
keys "$S193" Enter
wait_for 5 "$S193" -F 'No goal is currently set' || fail "Enter on /goal and a space did not show usage"
type_text "$S193" '/goal '
wait_for 5 "$S193" -E '^→ clear$' || fail "typing a space never offered goal controls"
keys "$S193" Up
wait_for 5 "$S193" -E '^→ resume$' || fail "Up did not wrap to resume"
keys "$S193" Tab
completed="$(wait_pane 5 "$S193" -E '^❯ /goal resume$')" || fail "Tab did not fill resume"
dump "Tab completed resume" "$completed"
expect_lacks "$completed" -E '^→ resume$' "Tab left the popup open"
keys "$S193" Enter
wait_for 5 "$S193" -F 'No goal is set' || fail "resume with no goal was silent"

submit "$S193" '/goal inspect the release notes'
started="$(wait_pane 5 "$S193" -F 'Pursuing goal')" || fail "setting a goal did not start a turn"
dump "the goal cell at submission" "$started"
expect_has "$started" -E '^● Goal set$' "the goal has no heading"
expect_has "$started" -E '^  ⎿  inspect the release notes$' "the objective did not hang under the heading"
expect_lacks "$started" -F '❯ inspect the release notes' "the goal also appeared as an ordinary message"
expect_lacks "$started" -F 'No goal is set.' "the old refusal contradicts the new goal"
keys "$S193" '?'
wait_for 5 "$S193" -F 'ctrl+c to interrupt' || fail "shortcut help offered to quit during goal work"
# An Esc and a letter that land in one read are Alt and that letter: whatever
# is typed after an Esc waits for what it closed to go.
keys "$S193" Escape
poll 5 eval '! pane_has "$S193" -F "ctrl+c to interrupt"' || fail "Esc did not close the shortcut help"
type_text "$S193" '/goal P'
filtered="$(wait_pane 5 "$S193" -E '^→ pause$')" || fail "no filtered pause suggestion mid-turn"
dump "filtered pause suggestion" "$filtered"
expect_lacks "$filtered" -E '^  (edit|clear|resume)$' "the first-word filter showed other controls"
keys "$S193" Tab Enter
paused="$(wait_pane 5 "$S193" -F 'Goal paused (/goal resume)')" || fail "pause was queued as text"
dump "paused while the reply runs" "$paused"
expect_has "$paused" -E '^● Goal paused$' "pause never landed in the conversation"
wait_summaries 20 "$S193" 1 -S -80 >/dev/null || fail "the paused turn did not settle"

# Edit the actual objective with a multiline paste. Cancellation and a
# declined replacement keep it paused and preserve its text.
submit "$S193" '/goal edit'
editor="$(wait_pane 5 "$S193" -F 'Enter to save')" || fail "edit did not label the composer"
dump "prefilled editor" "$editor"
expect_has "$editor" -F '❯ inspect the release notes' "the current objective was missing"
keys "$S193" C-u
tmux set-buffer $'review the draft\nand check the links'
tmux paste-buffer -p -t "$S193"
wait_for 5 "$S193" -F 'and check the links' || fail "the editor dropped a pasted line"
keys "$S193" Enter
edited="$(wait_pane 5 "$S193" -F 'Goal updated')" || fail "Enter did not save the edit"
dump "saved goal edit" "$edited"
expect_has "$edited" -E '^● Goal updated$' "the edit has no heading"
expect_has "$edited" -E '^  ⎿  review the draft$' "the edited text is missing"
expect_has "$edited" -E '^     and check the links$' "the edit lost its hanging indent"
submit "$S193" '/goal replace me'
confirm="$(wait_pane 5 "$S193" -F 'Replace goal?')" || fail "replacement did not ask"
dump "replacement confirmation" "$confirm"
expect_has "$confirm" -F '❯ 1. Cancel' "the default would lose work"
keys "$S193" Enter
submit "$S193" '/goal '
summary="$(wait_pane 5 "$S193" -F 'Objective: review the draft')" || fail "the summary lost the edit"
dump "summary after declining a replacement" "$summary"
expect_has "$summary" -F 'Status: paused' "editing changed a paused goal"
expect_has "$summary" -F 'and check the links' "the summary lost the second line"
expect_has "$summary" -F 'Tokens used:' "the summary lacks usage"
rollout="$(find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | head -1)"
wait_file 5 "${rollout:-/nonexistent}" -F '"objective":"review the draft\nand check the links"' ||
	fail "the saved session lacks the edited goal"
keys "$S193" C-c
wait_gone 5 "$S193" || fail "the first instance did not close"

launch -c "$WORK" -w 'Resume paused goal' "$S193" 100 30 "$GOAL_APP --continue"
restored="$(pane "$S193")"
dump "reopened paused goal" "$restored"
expect_has "$restored" -F 'review the draft' "the resume prompt lost the saved goal"
keys "$S193" Escape
wait_for 5 "$S193" -F 'Goal paused (/goal resume)' || fail "Esc did not leave the goal paused"
tmux resize-window -t "$S193" -x 90 -y 34
keys "$S193" C-o
transcript="$(wait_pane 5 "$S193" -F 'T R A N S C R I P T')" || fail "Ctrl+O never opened the transcript"
dump "transcript after reopen" "$transcript"
expect_has "$transcript" -F '⎿  review the draft' "the saved edit disappeared on reopen"
expect_has "$transcript" -E '^● Goal updated$' "the transcript lost the edited cell"
keys "$S193" Home
original="$(wait_pane 5 "$S193" -F 'inspect the release notes')" || fail "the original goal disappeared on edit"
dump "original goal after reopen" "$original"
expect_has "$original" -E '^● Goal set$' "the original goal lost its heading after a restart"
expect_has "$original" -E '^  ⎿  inspect the release notes$' "the original objective changed with the edit"
expect_has "$original" -E '^● Goal paused$' "the pause disappeared on reopen"
keys "$S193" C-o
wait_for 5 "$S193" -F 'Goal paused (/goal resume)' || fail "did not return to the conversation"
submit "$S193" '/goal resume'
resuming="$(wait_pane 5 "$S193" -F 'Pursuing goal')" || fail "resume did not restart work"
dump "resumed goal" "$resuming"
expect_has "$resuming" -E '^● Goal resumed$' "resume never landed in the conversation"
keys "$S193" Escape
wait_for 5 "$S193" -F 'Goal paused (/goal resume)' || fail "interrupt did not pause the goal"
submit "$S193" '/goal clear'
cleared="$(wait_pane 5 "$S193" -F 'Goal cleared')" || fail "clear was silent"
dump "cleared goal" "$cleared"
expect_has "$cleared" -E '^● Goal cleared$' "clear never landed in the conversation"
expect_lacks "$cleared" -F 'Goal paused (/goal resume)' "the footer still says paused"
wait_file 5 "${rollout:-/nonexistent}" -F '"type":"goal_cleared"' || fail "clear did not persist"
expect_file_has "${rollout:-/nonexistent}" -F '"text":"inspect the release notes"' "clear removed the conversation"

# A refused first prompt must also disappear from the goal metadata.
submit "$S193" '/goal hook demo: block my prompt'
wait_for 12 "$S193" -F 'Prompt blocked by' || fail "the blocked goal did not respect UserPromptSubmit"
keys "$S193" C-c C-c
wait_gone 5 "$S193" || fail "the resumed instance did not close"
expect_file_lacks "${rollout:-/nonexistent}" -F 'block my prompt' "a rejected objective leaked through the rollout"
launch -c "$WORK" "$S193" 100 30 "$GOAL_APP --continue"
submit "$S193" '/goal'
wait_for 5 "$S193" -F 'No goal is currently set' || fail "the cleared goal returned on resume"

# Ctrl+O follows the tail. Only a pinned heading can be visible above
# the last steps of an objective taller than the terminal.
type_text "$S193" '/goal '
tmux set-buffer "$(printf 'step %02d: verify **日本語**\n' {1..38})"
tmux paste-buffer -p -t "$S193"
keys "$S193" Enter
wait_for 5 "$S193" -F 'Pursuing goal' || fail "the pasted objective did not start"
keys "$S193" C-o
long="$(wait_pane 5 "$S193" -F 'T R A N S C R I P T')" || fail "missing transcript"
dump "long goal in the transcript" "$long"
expect_has "$long" -E '^● Goal set$' "the heading scrolled off a long goal"
expect_lacks "$long" -F 'step 01:' "the pager did not open inside the objective"
expect_has "$long" -F 'step 38: verify **日本語**' "the objective did not stay literal"
