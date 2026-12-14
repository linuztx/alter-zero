#!/usr/bin/env bash
# Phase 198 — share a parked chat across three terminals
# The lock and gate stay with the first process even off screen. All
# three terminals can type without a transfer, even inside a question.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
host="${S}_writer"
a="${S}_one"
b="${S}_two"
work="$(work_dir)"
cmd="env $CFG_ENV_NOHIST ALTER_ZERO_CHUNK_DELAY_MS=3 $BIN_ABS"
launch -c "$work" "$host" 118 38 "$cmd"
submit "$host" '!echo spruce'
wait_for 8 "$host" -F '⎿  spruce' || fail 'no original command'
file="$(find "$SMOKE_SESSIONS" -name 'rollout-*.jsonl' -type f | head -1)"
for visitor in "$a" "$b"; do
	launch -c "$work" "$visitor" 106 36 "$cmd"
	keys "$visitor" Left
	wait_for 5 "$visitor" -E 'echo spruce +Ready' || fail 'missing live ready row'
	keys "$visitor" Down Enter
	wait_for 5 "$visitor" -E "$FOOTER_RE" || fail 'visitor did not join'
done
# An attached idle owner must stay live even after changing chats locally.
keys "$host" Left n
wait_for 5 "$host" -E "$FOOTER_RE" || fail 'host did not switch'
submit "$host" '!echo birch'
wait_for 5 "$host" -F '⎿  birch' || fail 'new foreground chat did not start'
submit "$a" 'ask me some questions'
coffee="What's your favorite way to drink coffee?"
for visitor in "$a" "$b"; do
	if ! shown="$(wait_pane 12 "$visitor" -F "$coffee")"; then
		dump 'parked question' "$shown"
		fail 'question did not reach both terminals'
		exit 1
	fi
	expect_lacks "$shown" -F 'birch' 'the other chat leaked into the live session'
done
keys "$a" 4
wait_for 5 "$b" -F '❯' || fail 'no answer field'
type_text "$a" 'Oat '
wait_for 5 "$b" -F 'Oat' || fail 'the other keyboard could not see the in-progress answer'
tmux set-buffer -- 'latte'
tmux paste-buffer -p -t "$b"
wait_for 5 "$a" -F 'Oat latte' || fail 'bracketed paste missed the shared answer'
keys "$a" Enter
wait_for 5 "$b" -F '[ ] Preview panel' || fail 'answer did not advance the live question'
keys "$b" 1 Down Down Down Down Enter
wait_for 5 "$b" -F 'Arrow function' || fail 'multi-select did not advance'
keys "$b" 1
wait_for 5 "$b" -F 'Submit answers' || fail 'no submit page'
keys "$b" Enter
wait_file 10 "$file" -F 'Oat latte' || fail 'the original writer did not record the answer'
expect_file_lacks "$file" -F 'birch' 'attached input crossed conversations'
expect_lacks "$(pane "$host")" -F 'coffee' 'the parked modal took the foreground'
# Sudden EOF cannot disrupt the original session or the other keyboard.
tmux kill-session -t "$b"
keys "$host" Left
wait_for 12 "$host" -E 'echo spruce +Ready' || fail 'the parked turn did not finish'
keys "$host" Down Enter
wait_for 5 "$host" -F 'Oat latte' || fail 'host did not recover original chat'
wait_for 5 "$host" -E "$FOOTER_RE" || fail 'host did not recover input'
submit "$a" '!echo still-shared'
wait_for 8 "$host" -F '⎿  still-shared' || fail 'remaining terminal could not send after disconnect'
keys "$host" C-c
wait_gone 10 "$host" || fail 'the host did not exit'
if ! list="$(wait_pane 5 "$a" -E 'echo spruce +Inactive')"; then
	dump 'list after the host exits' "$list"
	fail 'host exit did not return to the local list'
fi
