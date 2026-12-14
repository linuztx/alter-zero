#!/usr/bin/env bash
# Phase 197 — attach to a live session and transfer control at a real gate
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
launch -c "$work" "$reader" 105 35 "$cmd"
keys "$reader" Left
wait_for 5 "$reader" -F "$name" || fail 'the host was not listed'
keys "$reader" C-g / c e d a r
if ! shown="$(wait_pane 5 "$reader" -E '› ● cedar permission +Needs input')"; then
	dump 'live external row' "$shown"
	fail 'no live gate status for the external chat'
fi
keys "$reader" Enter
if ! shown="$(wait_pane 5 "$reader" -F "$question")"; then
	dump 'mirroring an unfinished turn' "$shown"
	fail 'no live permission request in the second terminal'
	exit 1
fi
expect_has "$shown" -F 'Mirroring' 'the visitor should be an observer'
expect_has "$shown" -F 'ctrl+t take control' 'missing control hint'
keys "$reader" 1 Enter Left
list="$(wait_pane 5 "$reader" -F 'Search: cedar')" || fail 'Left did not restore search'
expect_has "$list" -F 'Group: Status' 'detaching lost grouping'
expect_has "$list" -F '› ● cedar permission' 'detaching lost selection'
keys "$reader" Enter
wait_for 5 "$reader" -F "$question" || fail 'observer answered the gate or could not rejoin'
keys "$reader" C-t
wait_for 5 "$reader" -F 'Controlling' || fail 'visitor never gained control'
wait_for 5 "$owner" -F 'ctrl+t take control' || fail 'host has no way to reclaim control'
keys "$owner" 1 Enter
tmux resize-window -t "$reader" -x 86 -y 32
wait_for 5 "$reader" -F 'Controlling' || fail 'resize lost control'
keys "$reader" 3
wait_for 12 "$owner" -F 'left the file alone' || fail 'the new controller did not resolve the original request'
wait_for 12 "$reader" -F 'left the file alone' || fail 'the controller never saw the result'
wait_summaries 12 "$owner" 1 -S -120 >/dev/null || fail 'the host did not settle'
submit "$reader" 'second-terminal table'
wait_file 5 "$file" -F 'second-terminal table' || fail 'the visitor did not send to the original writer'
wait_summaries 20 "$owner" 2 -S -160 >/dev/null || fail 'the same agent did not continue'
expect_eq "$(find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | wc -l | tr -d ' ')" 1 'attachment started a second recording'
keys "$owner" C-t
wait_for 5 "$reader" -F 'Mirroring' || fail 'the host did not reclaim control'
type_text "$owner" 'private-draft'
wait_for 5 "$owner" -F 'private-draft' || fail 'the host did not regain input'
keys "$reader" C-t
wait_for 5 "$reader" -F 'Controlling' || fail 'second transfer failed'
expect_lacks "$(pane "$reader")" -F 'private-draft' 'a local draft leaked into the mirror'
keys "$reader" Escape
wait_for 5 "$reader" -F 'Search: cedar' || fail 'Esc should detach, not open /resume'
wait_for 5 "$owner" -F 'private-draft' || fail 'detaching lost the original draft'
keys "$owner" C-u
submit "$owner" '!echo returned-control'
wait_file 8 "$file" -F 'returned-control' || fail 'detaching did not hand control back'
