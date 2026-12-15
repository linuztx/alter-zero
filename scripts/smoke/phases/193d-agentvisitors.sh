#!/usr/bin/env bash
# Phase 193d — two visitors and a pair of sessions visiting one another
#
# The picker belongs to the terminal. It must never forward through to
# a second session or share its own cover (docs/sessions/agent-center.md).

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
export ALTER_ZERO_AGENT_CENTER=1

a="${S}_alpha"
b="${S}_beta"
c="${S}_gamma"
private="${S}_private"
launch -c "$(work_dir alpha)" "$a" 108 32 "$APP_ABS"
launch -c "$(work_dir beta)" "$b" 96 28 "$APP_ABS"
launch -c "$(work_dir gamma)" "$c" 80 24 "$APP_ABS"
launch -c "$(work_dir private)" "$private" 90 25 "env ALTER_ZERO_AGENT_CENTER=0 $APP_ABS"

visit() {
	keys "$1" C-g
	require_pane_text "$1" 'All 3'
	expect_lacks "$(pane "$1")" -F '~/private' 'a private session was discoverable'
	type_text "$1" "/$2"
	require_pane_text "$1" 'All 1'
	keys "$1" Enter
	require_pane_text "$1" '● Live'
	require_pane_text "$1" "$3"
}

expect_lacks "$(pane "$private")" -F '← for agents' 'a private session advertised the agent center'
submit "$private" /agents
require_pane_text "$private" 'Agent center disabled'
type_text "$a" 'draft A'
type_text "$b" 'draft B'
type_text "$c" 'draft C'
visit "$a" beta 'draft B'
require_pane_text "$b" '● Shared'
visit "$c" beta 'draft B'
require_pane_text "$b" '● Shared (2)'
# Each extra client can submit keys to the owner. The third one keeps
# its smaller viewport, and the others must follow a live resize.
type_text "$a" 1
require_pane_text "$b" 'draft B1'
require_pane_text "$c" 'draft B1'
type_text "$c" 2
require_pane_text "$a" 'draft B12'
require_pane_text "$b" 'draft B12'
tmux resize-window -t "$c" -x 64 -y 18
type_text "$b" 3
require_pane_text "$c" 'draft B123'
require_pane_text "$a" 'draft B123'
dump "smaller live visitor" "$(pane "$c")"

# B visits A, which is already visiting B. The dimensions should never
# shrink recursively. Each terminal is now typing into the other's app.
visit "$b" alpha 'draft A'
type_text "$b" 4
require_pane_text "$b" 'draft A4'
type_text "$a" 5
require_pane_text "$c" 'draft B1235'
expect_lacks "$(pane "$b")" -F 'draft B1235' 'the local switcher was shared recursively'
keys "$c" C-g
require_pane_text "$c" 'All 3'
keys "$c" h
require_pane_text "$c" 'draft C'
keys "$a" C-g
require_pane_text "$a" 'All 3'
keys "$a" h
require_pane_text "$a" 'draft A4'
keys "$b" C-g
require_pane_text "$b" 'All 3'
keys "$b" h
require_pane_text "$b" 'draft B1235'
released() { ! pane_has "$b" -F '● Shared'; }
poll 5 released || fail 'a departed visitor was still counted'

# A local overlay also survives being covered. It should not replace the
# visited session's view or lose its draft when closed.
keys "$a" C-o
require_pane_text "$a" 'T R A N S C R I P T'
visit "$a" gamma 'draft C'
keys "$a" C-g
require_pane_text "$a" 'Agent command center'
keys "$a" h
require_pane_text "$a" 'T R A N S C R I P T'
keys "$a" C-o
require_pane_text "$a" 'draft A4'

# Let a command at home finish while another project covers it. Its
# status updates in the list, and only the return may show its output.
keys "$a" C-u
submit "$a" '!while [ ! -f release ]; do sleep 0.1; done; cat release'
require_pane_text "$a" 'Running…'
visit "$a" beta 'draft B1235'
keys "$a" C-g
require_pane_text "$a" 'Working 1'
printf 'the home command finished\n' >"$SMOKE_HOME/alpha/release"
require_pane_text "$a" 'Working 0'
keys "$a" Escape
require_pane_text "$a" 'draft B1235'
expect_lacks "$(pane "$a")" -F 'the home command finished' 'a hidden commit overwrote the shared view'
keys "$a" C-g h
require_pane_text "$a" 'the home command finished'
expect_eq "$(pane "$a" -S -60 | grep -cF 'the home command finished')" 1 'the pending commit was not flushed exactly once'
