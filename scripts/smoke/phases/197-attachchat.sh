#!/usr/bin/env bash
# Phase 197 — attach to a live session and share the original gate, draft and transcript
# Independent terminals, one conversation, one writer. The question cannot
# come from disk: it is the host's still-unanswered tool request.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
owner="${S}_host"
reader="${S}_visitor"
work="$(work_dir)"
cmd="env $CFG_ENV_NOHIST ALTER_ZERO_CHUNK_DELAY_MS=4 $BIN_ABS"
question='Do you want to create hello.py?'
name='cedar permission'
launch -c "$work" "$owner" 120 38 "$cmd"
submit "$owner" "$name"
wait_for 12 "$owner" -F "$question" || { fail 'host never reached the gate'; exit 1; }
file="$(find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | head -1)"
launch -c "$work" "$reader" 120 38 "$cmd"
keys "$reader" Left
wait_for 5 "$reader" -F "$name" || fail 'the host was not listed'
keys "$reader" C-g / c e d a r
if ! shown="$(wait_pane 5 "$reader" -E '› ● cedar permission +Needs input')"; then
	dump 'live external row' "$shown"
	fail 'no live gate status for the external chat'
fi
keys "$reader" Enter
if ! shown="$(wait_pane 5 "$reader" -F "$question")"; then
	dump 'joining an unfinished turn' "$shown"
	fail 'no live permission request in the second terminal'
	exit 1
fi
expect_lacks "$shown" -Ei 'mirroring|controlling|take control|read-only|fork|open in another' 'a separate control page replaced the chat'
expect_eq "$shown" "$(pane "$owner")" 'same-size terminals should show exactly the same permission and history'
keys "$reader" C-o
wait_for 5 "$reader" -F 'T R A N S C R I P T' || { fail 'no native transcript over the live permission'; exit 1; }
expect_has "$(pane "$reader")" -F 'Waiting…' 'the pending call was absent from Ctrl+O'
expect_has "$(pane "$owner")" -F "$question" 'transcript navigation displaced the host'
keys "$reader" Escape
wait_for 5 "$reader" -F "$question" || fail 'transcript did not return to the live gate'
keys "$reader" C-d
wait_for 5 "$reader" -F 'C O N T E X T' || { fail 'no Ctrl+D over the live permission'; exit 1; }
expect_has "$(pane "$reader")" -F "$name" 'permission context did not show the writer’s request'
keys "$reader" Tab
wait_for 5 "$reader" -F 'C L A S S I F I E R' || fail 'Tab reached the permission instead of the classifier'
expect_has "$(pane "$owner")" -F "$question" 'context navigation displaced the host'
keys "$reader" C-d Enter
wait_for 5 "$reader" -F "$question" || fail 'closing context confirmed the unseen approval'
keys "$owner" Down
wait_for 5 "$reader" -F '❯ 2.' || fail 'host navigation did not reach the other terminal'
tmux resize-window -t "$reader" -x 86 -y 32
wait_for 5 "$reader" -F "$question" || fail 'resize lost the live gate'
keys "$reader" Down Enter
wait_for 12 "$owner" -F 'left the file alone' || fail 'the second terminal did not resolve the original request'
wait_for 12 "$reader" -F 'left the file alone' || fail 'the second terminal never saw the result'
wait_summaries 12 "$owner" 1 -S -120 >/dev/null || fail 'the host did not settle'
wait_for 5 "$reader" -E "$FOOTER_RE" || fail 'normal footer missing'
type_text "$owner" 'second-terminal tabl'
wait_for 5 "$reader" -xF '❯ second-terminal tabl' || fail 'draft not shared'
keys "$reader" Left Right e
wait_for 5 "$owner" -xF '❯ second-terminal table' || fail 'Left in the draft detached or editing diverged'
keys "$reader" Enter
wait_file 5 "$file" -F 'second-terminal table' || fail 'the visitor did not send to the original writer'
wait_summaries 20 "$owner" 2 -S -160 >/dev/null || fail 'the same agent did not continue'
expect_eq "$(find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | wc -l | tr -d ' ')" 1 'attachment started a second recording'
keys "$reader" C-o Home
wait_for 5 "$reader" -F "❯ $name" || fail 'Ctrl+O did not reach the start of the original transcript'
keys "$reader" q
wait_for 5 "$reader" -E "$FOOTER_RE" || fail 'q did not return to chat'
# A large paste crosses several input frames but arrives exactly once.
head -c 160000 /dev/zero | tr '\0' x | tmux load-buffer -
tmux paste-buffer -p -t "$reader"
wait_for 5 "$owner" -F '[Pasted Content 160000 chars]' || { fail 'large paste was split or detached the keyboard'; exit 1; }
keys "$owner" BSpace
wait_for 5 "$reader" -xF '❯' || fail 'deleting the shared paste left a stale draft'
keys "$reader" Left
list="$(wait_pane 5 "$reader" -F 'Search: cedar')" || fail 'Left did not restore search'
expect_has "$list" -F 'Group: Status' 'detaching lost grouping'
expect_has "$list" -F 'cedar permission' 'detaching lost selection'
expect_has "$(pane "$owner")" -E "$FOOTER_RE" 'detaching changed the host screen'
