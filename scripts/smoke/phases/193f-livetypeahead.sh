#!/usr/bin/env bash
# Phase 193f — rapid switches and queued keys stay with the intended owner
#
# No pause between a picker gesture, its choice and typing. Waiting for
# discovery or the first frame cannot send that typing home. A switch
# after a long burst must drain the old keyboard. See
# docs/sessions/command-center.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
smoke_live_sessions
a="${S}_owner"
b="${S}_viewer"
c="${S}_third"
live="$LIVE_ENV ALTER_ZERO_STARTUP_DELAY_MS=80 $BIN_ABS"
launch -c "$(work_dir alpha)" "$a" 90 28 "$live"
launch -c "$(work_dir beta)" "$b" 90 28 "$live"
keys "$b" Left Down Enter q u i c k
require_text "$a" "❯ quick"
require_text "$b" "❯ quick"
require_text "$b" "F6 agents"
keys "$a" C-c
require_text "$b" "← for agents"
launch -c "$(work_dir gamma)" "$c" 90 28 "$live"
keys "$b" F6
require_text "$b" "All 3"
keys "$b" / g a m m a Enter a b c
require_text "$c" "❯ abc"
require_text "$b" "❯ abc"
expect_lacks "$(pane "$a")" -F "abc" "the old owner received the new owner's keys"
keys "$c" C-c
require_text "$b" "← for agents"
# A long raw key burst followed by an immediate detach. A replay from
# the wrong session, an overfull queue or an early EOF loses the suffix.
type_text "$b" "$(printf 'w%.0s' {1..2200})finish-here"
keys "$b" F6 h
require_text "$c" "finish-here"
require_text "$b" "← for agents"
expect_lacks "$(pane "$b" -S -50)" -F "finish-here" "the guest's draft appeared at home"
# The final draft is still fully editable on the owner.
keys "$c" C-c
require_text "$c" "← for agents"

# Returning home needs no discovery results. An immediate clear and the
# first keystroke in the new draft must operate on home in the same read.
type_text "$b" "private-draft"
require_text "$b" "❯ private-draft"
# Esc clears the search even when discovery is still in progress. The
# following Enter has to select gamma, never submit the private draft.
keys "$b" F6 / g a m m a Escape Enter
require_text "$b" "F6 agents"
type_text "$c" "shared-draft"
require_text "$b" "❯ shared-draft"
keys "$b" F6 h C-c x
require_text "$b" "❯ x"
expect_has "$(pane "$b")" -F "~/beta" "the return home was cancelled by the next key"
expect_has "$(pane "$c")" -F "❯ shared-draft" "a key after returning home edited the remote draft"
keys "$b" C-c
keys "$c" C-c
require_text "$b" "← for agents"
require_text "$c" "← for agents"

# Three keyboards edit the same draft, including simultaneous writers.
# Their interleaving can vary. The resulting contents and order on every
# screen must agree, with each character retained once.
require_text "$b" "~/beta"
for peer in "$a" "$b"; do
	keys "$peer" F6 / g a m m a Enter
	require_text "$peer" "F6 agents"
done
tmux send-keys -t "$a" -l aaaaaa \; send-keys -t "$b" -l bbbbbb \; send-keys -t "$c" -l cccccc
draft() { pane "$1" | sed -n 's/^❯ //p' | tail -n 1; }
converged() {
	local text
	text="$(draft "$c")"
	[ "${#text}" = 18 ] && [ "${text//[bc]/}" = aaaaaa ] &&
		[ "${text//[ac]/}" = bbbbbb ] && [ "${text//[ab]/}" = cccccc ] &&
		[ "$text" = "$(draft "$a")" ] && [ "$text" = "$(draft "$b")" ]
}
poll 6 converged || fail "concurrent editors did not converge on the same draft"
