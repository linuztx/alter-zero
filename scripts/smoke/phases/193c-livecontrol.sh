#!/usr/bin/env bash
# Phase 193c — an owner can look away and both keyboards still have control
#
# Exercise two-way attachment, an interrupt, the open-elsewhere notice,
# private registration and a shared overlay opened while its host is away.
# See docs/sessions/command-center.md and docs/sessions/session-lock.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
smoke_live_sessions "$SMOKE_TMP/isolated"

a="${S}_first"
b="${S}_second"
locked="${S}_locked"
other="${S}_other"
live="$LIVE_ENV ALTER_ZERO_STARTUP_DELAY_MS=150"
join_other() {
	keys "$1" F6
	require_text "$1" "All 2"
	keys "$1" Down Enter
	require_text "$1" "F6 agents"
}
home() {
	keys "$1" F6
	require_text "$1" "Agent command center"
	keys "$1" h
}

launch "$a" 100 32 "$live $BIN_ABS"
submit "$a" "!echo OWNER"
require_text "$a" "⎿  OWNER"
# A second process can follow the owner from its read-only notice. It
# cannot advertise that notice as a separate writable copy of the chat.
notice="This conversation is open in another app"
launch -w "$notice" "$locked" 110 32 "$live $BIN_ABS --continue"
require_text "$locked" "← for agents"
keys "$locked" Left
require_text "$locked" "All 2"
keys "$locked" Down Enter
require_text "$locked" "F6 agents"
# The live limit counts UTF-8 bytes. A paste right at it becomes one
# placeholder on the owner. One more byte must leave that draft untouched.
python3 -c 'import sys; sys.stdout.buffer.write("é".encode() * 4194304)' > "$SMOKE_TMP/paste"
tmux load-buffer "$SMOKE_TMP/paste"
tmux paste-buffer -p -d -t "$locked"
placeholder="❯ [Pasted Content 4194304 chars]"
require_text "$a" "$placeholder"
require_text "$locked" "$placeholder"
printf x >> "$SMOKE_TMP/paste"
tmux load-buffer "$SMOKE_TMP/paste"
tmux paste-buffer -p -d -t "$locked"
require_text "$locked" "Paste over 8 MiB"
keys "$locked" Escape
require_text "$locked" "$placeholder"
require_text "$a" "$placeholder"
keys "$a" BSpace
require_text "$locked" "← for agents"
# With the smoke suite's clipboard disabled, a remote paste image
# request should surface the same recovery advice on both terminals.
keys "$locked" C-v
require_text "$a" "Failed to paste image"
require_text "$locked" "Failed to paste image"
submit "$locked" "!sleep 30"
require_text "$locked" "Running…"
require_text "$a" "Running…"
keys "$locked" Escape
require_text "$a" "Interrupted by user"
require_text "$locked" "Interrupted by user"
home "$locked"
require_text "$locked" "$notice"
keys "$a" F6
require_text "$a" "No other live sessions"
keys "$a" Escape
require_text "$a" "← for agents"

launch "$other" 84 24 "$live ALTER_ZERO_SESSIONS_DIR=$SMOKE_TMP/isolated $BIN_ABS"
keys "$other" F6
require_text "$other" "No other live sessions"
private="${S}_private"
launch "$private" 90 28 "env $CFG_ENV_NOHIST ALTER_ZERO_LIVE_SESSIONS=0 $BIN_ABS"
expect_lacks "$(pane "$private")" -F "← for agents" "disabled terminal still advertised live sharing"
submit "$private" "/agents"
require_text "$private" "Live sessions unavailable"
launch "$b" 84 24 "$live $BIN_ABS"
type_text "$a" "draft A"
type_text "$b" "draft B"
join_other "$a"
require_text "$a" "❯ draft B"
join_other "$b"
require_text "$b" "❯ draft A"
type_text "$a" "2"
type_text "$b" "1"
require_text "$a" "❯ draft B2"
require_text "$b" "❯ draft A1"
# B's private display is looking at A. A's Ctrl+O still operates B.
keys "$a" C-o
require_text "$a" "T R A N S C R I P T"
require_text "$b" "❯ draft A1"
home "$b"
require_text "$b" "T R A N S C R I P T"
keys "$b" C-o
require_text "$a" "❯ draft B2"
require_text "$b" "❯ draft B2"
home "$a"
require_text "$a" "❯ draft A1"
note "home after both sessions operated each other"
pane "$a"
pane "$b"

# A quit from A's attached keyboard ends B, even while B's display is
# showing its private switcher. It must never quit or clear A's home.
join_other "$a"
require_text "$a" "❯ draft B2"
keys "$b" F6
require_text "$b" "Agent command center"
keys "$a" C-c
require_text "$a" "← for agents"
submit "$a" "/quit"
wait_gone 5 "$b" || fail "a quit from the attached keyboard left the owner running"
require_text "$a" "Live session ended"
keys "$a" Escape
require_text "$a" "❯ draft A1"
