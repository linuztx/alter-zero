#!/usr/bin/env bash
# Phase 193f — a visitor can run a shell in the other project, change settings and quit
#
# The larger visitor never changes the owner's geometry. A departing
# terminal must deliver even its last key and clear the shared indicator
# without waiting for a resize (docs/sessions/agent-center.md).

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
export ALTER_ZERO_AGENT_CENTER=1

home="${S}_home"
owner="${S}_owner"
a="$(work_dir home)"
b="$(work_dir owner)"
launch -c "$b" "$owner" 92 26 "$APP_ABS"
launch -c "$a" "$home" 110 30 "$APP_ABS"

visit() {
	keys "$home" C-g
	require_pane_text "$home" 'All 2'
	keys "$home" Down Enter
	require_pane_text "$home" '● Live'
	require_pane_text "$owner" '● Shared'
}
type_text "$home" 'unsent local draft'
visit
submit "$home" '!echo owner-file >> proof && cat proof'
keys "$home" C-g h
require_pane_text "$home" 'unsent local draft'
require_pane_text "$owner" '⎿  owner-file'
released() { ! pane_has "$owner" -F '● Shared'; }
poll 5 released || fail 'the owner still shows a departed terminal'
expect_eq "$(cat "$b/proof")" 'owner-file' 'the shell ran more or less than once'
[ ! -e "$a/proof" ] || fail 'the shell ran in the visiting directory'
dump "the shell ran in the owner" "$(pane "$owner")"

# Enter a page on one keyboard and edit the search on the other.
visit
require_pane_text "$home" '⎿  owner-file'
submit "$home" /settings
require_pane_text "$owner" 'Type to search'
type_text "$owner" retry
require_pane_text "$home" '(1/1)'
keys "$home" Enter
wait_for 6 "$owner" -E 'Error retry +5' || fail 'the setting did not change on the owner'
keys "$home" Escape
require_pane_text "$owner" '→ Hide thinking'
keys "$owner" Escape
require_pane_text "$home" '← for agents'
require_pane_text "$home" 'Error retry: 5'

# Quitting acts on the selected process. The visiting terminal stays up
# and can return to its untouched draft from the disconnect notice.
submit "$home" /quit
wait_gone 8 "$owner" || fail 'quitting from the visitor did not close the owner'
require_pane_text "$home" 'Session disconnected'
keys "$home" C-c
require_pane_text "$home" 'unsent local draft'
expect_lacks "$(pane "$home")" -F 'owner-file' 'home retained the other session’s shell'
