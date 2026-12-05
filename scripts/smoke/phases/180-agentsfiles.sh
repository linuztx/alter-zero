#!/usr/bin/env bash
# Phase 180 — agents sharing a directory: a rewind keeps the files, /resume leaves out the live one

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Agents running side by side share one working directory
# (docs/sessions/live-sessions.md *What two agents in one directory share*),
# and two guards keep one from undoing another's work:
#
# - A rewind's checkpoint restore (docs/sessions/checkpoint.md) resets the
#   whole tree, so beside another agent it would undo that agent's edits. A
#   backtrack there rewinds the conversation only, the file stays as it was,
#   and a toast says the files were kept. Once the other agent is ended, the
#   same backtrack resets the file again.
# - The `/resume` picker leaves out the conversation another live agent is
#   recording: loading it would make two writers of one rollout file. A
#   conversation from an earlier launch is still offered.
#
# Checkpoints are on (the suite turns them off) in a throwaway work dir, so a
# restore can only ever touch this phase's own file.

S180="${S}_agentsfiles"
WORK="$(work_dir agentsfiles)"
CK_DIR="$(mktemp -d "$SMOKE_TMP/ck.XXXXXX")"
SESS_DIR="$(mktemp -d "$SMOKE_TMP/sess.XXXXXX")"
printf 'pristine\n' >"$WORK/file.txt"
FILES_APP="env $CFG_ENV_NOHIST ALTER_ZERO_CHECKPOINTS=1 ALTER_ZERO_CHECKPOINTS_DIR=$CK_DIR ALTER_ZERO_SESSIONS_DIR=$SESS_DIR ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN_ABS"

# idle SESSION — no turn is running.
idle() { ! pane_has "$1" -F 'esc to interrupt'; }

# ---- an earlier conversation, for the picker to offer ----
launch -c "$WORK" "$S180" 100 30 "$FILES_APP; echo FILES_APP_EXITED; sleep 60"
submit "$S180" "an earlier chat"
wait_for 20 "$S180" -S -60 -- -E "^$SUMMARY_RE" || fail "the earlier launch's turn never settled"
keys "$S180" C-c
wait_for 10 "$S180" -F 'FILES_APP_EXITED' || fail "the earlier launch did not quit"
tmux kill-session -t "$S180" 2>/dev/null

# ---- agent 1 changes the file; agent 2 starts beside it ----
launch -c "$WORK" "$S180" 100 30 "$FILES_APP"
submit "$S180" "$USER_MSG"
wait_for 20 "$S180" -S -60 -- -E "^$SUMMARY_RE" || fail "agent 1's first turn never settled"
submit "$S180" "!echo mutated > file.txt"
wait_file 10 "$WORK/file.txt" -Fx mutated || fail "agent 1's shell turn did not change the file"
poll 10 idle "$S180" || fail "agent 1's shell turn did not end"
submit "$S180" "/new"
wait_for 10 "$S180" -F '· ← 2 agents' || fail "/new did not start a second agent"

# ---- the picker leaves out agent 1's conversation ----
submit "$S180" "/resume"
picker="$(wait_pane 10 "$S180" -F 'an earlier chat')"
dump "/resume in agent 2, with agent 1 live" "$picker"
expect_has "$picker" -F 'an earlier chat' "the picker does not offer the earlier launch's conversation"
expect_lacks "$picker" -F "$USER_MSG" "the picker offers the conversation agent 1 is still recording"
keys "$S180" Escape
wait_for 5 "$S180" -F '· ← 2 agents' || fail "Esc did not close the picker"

# ---- a backtrack beside agent 2 keeps the files ----
keys "$S180" M-Left
wait_for 5 "$S180" -S -200 -- -F "❯ $USER_MSG" || fail "Alt+← did not switch back to agent 1"
keys "$S180" Escape
wait_for 5 "$S180" -F 'esc again to edit previous message' || fail "the first Esc did not prime the backtrack"
keys "$S180" Escape
wait_for 5 "$S180" -F 'enter to edit message' || fail "the second Esc did not open the transcript preview"
keys "$S180" Enter
kept="$(wait_pane 5 "$S180" -F 'Files kept')"
dump "the backtrack beside another agent" "$kept"
expect_has "$kept" -F 'Files kept: other agents are working in this directory' "the backtrack did not say the files were kept"
expect_lacks "$kept" -F 'Reset files to the checkpoint' "the backtrack beside another agent reset the files"
expect_eq "$(cat "$WORK/file.txt")" "mutated" "the backtrack beside another agent changed the file"

# ---- alone again, the backtrack resets them ----
keys "$S180" C-c # the backtrack put the message back in the composer
wait_for 5 "$S180" -F '· ← 2 agents' || fail "C-c did not clear the recalled draft"
keys "$S180" Left
wait_for 5 "$S180" -F 'esc close' || fail "← did not open the Agents page"
keys "$S180" Down x
ended="$(wait_pane 5 "$S180" -F 'Ended agent 2')"
dump "agent 2 ended" "$ended"
expect_has "$ended" -F 'Ended agent 2' "x did not end the idle agent 2 at once"
keys "$S180" Escape
wait_for 5 "$S180" -F '· ← for agents' || fail "the footer did not go back to one agent"
submit "$S180" "$USER_MSG"
wait_for 20 "$S180" -S -60 -- -E "^$SUMMARY_RE" || fail "agent 1's turn after the rewind never settled"
keys "$S180" Escape
wait_for 5 "$S180" -F 'esc again to edit previous message' || fail "the first Esc did not prime the second backtrack"
keys "$S180" Escape
wait_for 5 "$S180" -F 'enter to edit message' || fail "the second Esc did not open the transcript preview again"
keys "$S180" Enter
reset="$(wait_pane 5 "$S180" -F 'Reset files to the checkpoint')"
dump "the backtrack with no other agent" "$reset"
expect_has "$reset" -F 'Reset files to the checkpoint for that message' "the backtrack alone did not say it reset the files"
wait_file 5 "$WORK/file.txt" -Fx pristine || fail "the backtrack alone did not reset the file (it reads '$(cat "$WORK/file.txt")')"
tmux kill-session -t "$S180" 2>/dev/null
