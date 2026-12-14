#!/usr/bin/env bash
# Phase 198 — transfer control of a parked chat across three terminals
# The lock and gate stay with the first process even off screen. Changing
# controllers must never transfer an unsent answer or promote an observer.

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
	wait_for 5 "$visitor" -F 'Mirroring' || fail 'visitor did not join'
done
# An attached idle owner must stay live even after changing chats locally.
keys "$host" Left n
wait_for 5 "$host" -E "$FOOTER_RE" || fail 'host did not switch'
submit "$host" '!echo birch'
wait_for 5 "$host" -F '⎿  birch' || fail 'new foreground chat did not start'
keys "$a" C-t
wait_for 5 "$a" -F 'Controlling' || fail 'no control of parked chat'
submit "$a" 'ask me some questions'
coffee="What's your favorite way to drink coffee?"
for visitor in "$a" "$b"; do
	if ! shown="$(wait_pane 12 "$visitor" -F "$coffee")"; then
		dump 'parked question' "$shown"
		fail 'question did not reach both terminals'
		exit 1
	fi
	expect_lacks "$shown" -F 'birch' 'the other chat leaked into the mirror'
done
keys "$a" 4
wait_for 5 "$a" -F 'enter answer' || fail 'no answer field'
type_text "$a" 'private-answer'
wait_for 5 "$a" -F 'private-answer' || fail 'no private answer'
keys "$b" C-t
wait_for 5 "$b" -F 'Controlling' || fail 'no transfer to second viewer'
wait_for 5 "$a" -F 'Mirroring' || fail 'first viewer kept control'
expect_lacks "$(pane "$b")" -F 'private-answer' 'unsent answer leaked between terminals'
keys "$a" 1 Enter
submit "$b" 'Oat latte'
wait_for 5 "$b" -F '[ ] Preview panel' || fail 'answer did not advance the live question'
keys "$b" 1 Down Down Down Down Enter
wait_for 5 "$b" -F 'Arrow function' || fail 'multi-select did not advance'
keys "$b" 1
wait_for 5 "$b" -F 'Submit answers' || fail 'no submit page'
keys "$b" Enter
wait_file 10 "$file" -F 'Oat latte' || fail 'the original writer did not record the answer'
expect_file_lacks "$file" -F 'private-answer' 'unsent draft was submitted'
expect_file_lacks "$file" -F 'birch' 'attached input crossed conversations'
expect_lacks "$(pane "$host")" -F 'coffee' 'the parked modal took the foreground'
# Sudden EOF returns control to the host, not the remaining observer.
tmux kill-session -t "$b"
keys "$host" Left
wait_for 12 "$host" -E 'echo spruce +Ready' || fail 'the parked turn did not finish'
keys "$host" Down Enter
wait_for 5 "$host" -F 'Oat latte' || fail 'host did not recover original chat'
wait_for 5 "$host" -E "$FOOTER_RE" || fail 'host did not recover input'
expect_has "$(pane "$a")" -F 'Mirroring' 'observer was automatically promoted'
submit "$host" '!echo reclaimed'
wait_file 8 "$file" -F 'reclaimed' || fail 'the original writer could not send'
keys "$host" C-c
wait_gone 10 "$host" || fail 'the host did not exit'
wait_for 5 "$a" -F 'Following saved updates' || fail 'host exit did not fall back to saved messages'
keys "$a" Left
wait_for 5 "$a" -E 'echo spruce +Inactive' || fail 'stale external status after host exit'
