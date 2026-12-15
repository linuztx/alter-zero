#!/usr/bin/env bash
# Phase 206 — new chats use the saved project mode, not a parked sibling's mode
# Phase 64's permission order, with two terminals on one of the writer's
# chats. The other chat keeps its own live gate but cannot seed a new one.
. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
writer="${S}_writer"
visitor="${S}_visitor"
work="$(work_dir)"
perms="$SMOKE_CFG/permissions.json"
see() {
	frame="$(wait_pane 10 "$1" -E "$2")" || { dump "$1" "$frame"; fail "missing $2"; exit 1; }
	dump "$1 — $2" "$frame"
}
new_chat() {
	keys "$writer" Left
	see "$writer" 'Agent command center'
	keys "$writer" n
	see "$writer" '^❯$'
	expect_has "$frame" -E "$(footer_mode_re "$1")" "new chat did not start in $1"
}

# No run seed. Both chats start in master after a single Shift+Tab from
# auto. A visitor tightens the first chat while the second is in focus.
launch -n -c "$work" "$writer" 120 34 "env $CFG_ENV_NOHIST env -u ALTER_ZERO_PERMISSION_MODE $BIN_ABS"
see "$writer" "$(footer_mode_re auto)"
keys "$writer" BTab
see "$writer" "$(footer_mode_re master)"
submit "$writer" '!echo cedar'
see "$writer" '⎿  cedar'
launch -n -c "$work" "$visitor" 120 34 "$APP_ABS"
see "$visitor" '^❯$'
keys "$visitor" Left
see "$visitor" 'echo cedar +Ready'
keys "$visitor" Down Enter
see "$visitor" '⎿  cedar'
new_chat master
keys "$visitor" BTab
see "$visitor" "$(footer_mode_re manual)"
wait_file 5 "$perms" -F '"mode": "manual"' || fail 'manual not saved'
new_chat manual
submit "$writer" 'permission demo'
see "$writer" 'Do you want to create hello\.py\?|Wrote .*hello\.py'
expect_has "$frame" -F 'Do you want to create hello.py?' 'the new gate did not ask before a write'
tmux kill-session -t "$visitor"
tmux kill-session -t "$writer"

# An explicit seed is different: even after a switch to auto, new chats
# use the run's edit override. The command line also outranks the variable.
for cmd in "env $CFG_ENV_NOHIST ALTER_ZERO_PERMISSION_MODE=edit $BIN_ABS" "$APP_ABS --permission-mode edit"; do
	launch -n -c "$work" "$writer" 120 34 "$cmd"
	see "$writer" "$(footer_mode_re edit)"
	keys "$writer" BTab
	see "$writer" "$(footer_mode_re auto)"
	new_chat edit
	expect_file_lacks "$perms" -F '"mode": "edit"' 'a run override reached the saved mode'
	tmux kill-session -t "$writer"
done

# A worktree switch carries the current gate's mode into that landing,
# but must not turn it into a CLI override for later chats.
git -C "$work" init -q
git -C "$work" -c user.name=Smoke -c user.email=smoke@example.invalid commit -qm fixture --allow-empty
launch -n -c "$work" "$writer" 140 34 "$APP_ABS --permission-mode edit"
see "$writer" "$(footer_mode_re edit)"
keys "$writer" BTab
see "$writer" "$(footer_mode_re auto)"
submit "$writer" /worktree
see "$writer" 'Browse worktrees'
keys "$writer" 2
see "$writer" 'Working directory changed to'
expect_has "$frame" -E "$(footer_mode_re auto)" 'the worktree switch lost the live mode'
new_chat edit
