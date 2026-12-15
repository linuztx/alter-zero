#!/usr/bin/env bash
# Phase 193c — control a waiting owner from the open-elsewhere notice
#
# The lock is still the owner's. A visitor controls its live prompt, then
# comes home to the same notice. Only after the owner exits may it resume
# and write to the original file itself (docs/sessions/session-lock.md).

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
export ALTER_ZERO_AGENT_CENTER=1

owner="${S}_owner"
visitor="${S}_visitor"
dir="$(work_dir project)"
notice="This conversation is open in another app"
question="Do you want to create hello.py?"
reply="Done — the file is written."
launch -c "$dir" "$owner" 96 40 "$APP_ABS"
submit "$owner" 'permission demo please'
require_pane_text "$owner" "$question"
launch -c "$dir" -w "$notice" "$visitor" 86 34 "$APP_ABS --continue"
require_pane_text "$visitor" '← for agents'
keys "$visitor" Left
require_pane_text "$visitor" 'Needs you 1'
center="$(pane "$visitor")"
dump "original session waiting on a tool" "$center"
expect_has "$center" -F '● permission demo please' 'the waiting session did not show its task'
expect_has "$center" -F 'All 1' 'the read-only copy was advertised as another live session'
# The picker starts on the holder when opened from the lock notice.
keys "$visitor" Enter
require_pane_text "$visitor" '● Live'
require_pane_text "$visitor" "$question"
expect_eq "$(tmux display-message -p -t "$visitor" '#{cursor_flag}')" 0 'the shared permission menu showed a text cursor'
keys "$visitor" Down
require_pane_text "$owner" "❯ 2."
keys "$owner" Up Tab
type_text "$visitor" "use pathlib"
require_pane_text "$owner" "use pathlib"
require_pane_text "$visitor" "use pathlib"
expect_eq "$(tmux display-message -p -t "$visitor" '#{cursor_flag}')" 1 'the amend field lost the shared cursor'
keys "$owner" Escape
require_pane_text "$visitor" '❯ 1.'
# The owner can be browsing its own command center when a visitor
# responds. Its picker stays local, and its home catches up on return.
keys "$owner" C-g
require_pane_text "$owner" 'Agent command center'
require_pane_text "$visitor" "$question"
keys "$visitor" 1
require_pane_text "$visitor" "$reply"
require_pane_text "$owner" 'Agent command center'
keys "$owner" h
require_pane_text "$owner" "$reply"
dump "approved on the visitor" "$(pane "$visitor")"
keys "$visitor" C-g
require_pane_text "$visitor" "Agent command center"
keys "$visitor" h
require_pane_text "$visitor" "$notice"
keys "$visitor" r
require_pane_text "$visitor" 'Still open in another app'
keys "$owner" C-c
wait_gone 6 "$owner" || fail 'owner did not quit'
keys "$visitor" r
require_pane_text "$visitor" '← for agents'
require_pane_text "$visitor" "$reply"
type_text "$visitor" 'back at the original composer'
require_pane_text "$visitor" 'back at the original composer'
expect_lacks "$(pane "$visitor")" -F "$notice" "the original lock was not released"
