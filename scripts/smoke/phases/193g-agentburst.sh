#!/usr/bin/env bash
# Phase 193g — direct session switches and a paste sent as individual keystrokes
#
# A terminal without bracketed paste can deliver thousands of ready keys
# before the network task gets a turn. Never drop the tail or spill it into
# another chat (docs/sessions/agent-center.md, docs/performance/input-latency.md).

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
export ALTER_ZERO_AGENT_CENTER=1

home="${S}_home"
first="${S}_first"
second="${S}_second"
launch -c "$(work_dir home)" "$home" 128 37 "$APP_ABS"
launch -c "$(work_dir alpha)" "$first" 114 31 "$APP_ABS"
launch -c "$(work_dir beta)" "$second" 122 34 "$APP_ABS"
type_text "$home" 'local draft'
type_text "$first" 'first draft'
type_text "$second" 'second draft'

visit() {
	keys "$home" C-g
	require_pane_text "$home" 'All 3'
	type_text "$home" "/$1"
	require_pane_text "$home" 'All 1'
	keys "$home" Enter
	require_pane_text "$home" "$2"
	require_pane_text "$home" '● Live'
}

visit alpha 'first draft'
type_text "$home" ' edited'
require_pane_text "$first" 'first draft edited'
visit beta 'second draft'
# send-keys -l, deliberately without the bracketed paste markers. The
# burst is longer than the queue and fits on one screen after wrapping.
burst="$(printf 'X%.0s' {1..1400})"
tmux send-keys -t "$home" -l -- " $burst end-of-burst"
require_pane_text "$second" 'end-of-burst'
require_pane_text "$home" 'end-of-burst'
for terminal in "$second" "$home"; do
	captured="$(pane "$terminal")"
	received="$(tr -cd X <<<"$captured")"
	expect_eq "${#received}" 1400 'missing or duplicated keys in the live draft'
done
dump 'the complete burst reached the other session' "$captured"

visit alpha 'first draft edited'
expect_lacks "$(pane "$home")" -F 'end-of-burst' 'a key went to the previous target'
keys "$home" C-g h
require_pane_text "$home" 'local draft'
expect_lacks "$(pane "$home")" -F 'end-of-burst' 'a key went to the local draft'
