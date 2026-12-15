#!/usr/bin/env bash
# Phase 193 — switch live sessions, edit the same draft, control a turn, come home
#
# A and B run in different projects with one config home. A third process
# has a different home. Nothing has recorded a rollout yet. Only the owner
# takes a turn, with keystrokes from both keyboards (docs/sessions/agent-center.md).

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
export ALTER_ZERO_AGENT_CENTER=1

home="${S}_home"
owner="${S}_owner"
other="${S}_other"
launch -c "$(work_dir home)" "$home" 104 28 "$APP_ABS"
launch -c "$(work_dir foreign)" "$other" 90 24 "env $CFG_ENV_NOHIST ALTER_ZERO_CONFIG_DIR=$SMOKE_TMP/foreign-config $BIN_ABS"
launch -c "$(work_dir owner)" "$owner" 100 26 "env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=300 ALTER_ZERO_CHUNK_DELAY_MS=150 $BIN_ABS"

both() { require_pane_text "$owner" "$1"; require_pane_text "$home" "$1"; }

keys "$home" Left
require_pane_text "$home" 'All 2'
center="$(pane "$home")"
dump "live sessions" "$center"
expect_has "$center" -F "Agent command center" "Left in an empty composer did not open the command center"
expect_has "$center" -F 'Group: Project' "the default grouping was not by project"
expect_has "$center" -F '~/home' "the local project was missing"
expect_has "$center" -F '~/owner' "the other project was missing"
expect_lacks "$center" -F 'foreign' "a different config home leaked into the picker"
keys "$home" Escape
require_pane_text "$home" '← for agents'
submit "$home" /agents
require_pane_text "$home" 'All 2'
keys "$home" Down Enter
require_pane_text "$home" '● Live'
both '~/owner'

# Empty Left on a visitor asks for its own switcher. The other terminal
# continues displaying a regular editable composer on this same chat.
keys "$home" Left
require_pane_text "$home" "Agent command center"
expect_lacks "$(pane "$owner")" -F 'Agent command center' 'the visitor opened the owner’s picker'
keys "$home" Escape
require_pane_text "$home" '● Live'
type_text "$owner" 'shared draft'
both 'shared draft'
keys "$home" Left
type_text "$home" 'X'
both 'shared drafXt'
keys "$owner" End
tmux set-buffer ' + pasted 界'
tmux paste-buffer -p -t "$home"
both 'shared drafXt + pasted 界'
dump "shared cursor and draft" "$(pane "$home")"

# The first terminal can drive an overlay in either direction. A resize
# under it changes the common dimensions and must not erase the draft.
keys "$home" C-o
both 'T R A N S C R I P T'
tmux resize-window -t "$home" -x 78 -y 20
both 'T R A N S C R I P T'
keys "$owner" C-o
both 'shared drafXt + pasted 界'
tmux resize-window -t "$home" -x 104 -y 28
both 'shared drafXt + pasted 界'
keys "$home" Enter
both 'esc to interrupt'
# An interrupt before the first token restores the draft instead. Wait
# until a real partial reply is visible (docs/input/interrupt.md).
both 'Sure thing'
keys "$home" C-g
require_pane_text "$home" 'Working 1'
keys "$home" h
require_pane_text "$home" '~/home'
type_text "$home" 'my local draft'
require_pane_text "$home" 'my local draft'
require_pane_text "$owner" 'esc to interrupt'

# Come back to the in-flight turn and interrupt it from the visitor.
keys "$home" C-g
require_pane_text "$home" 'Working 1'
keys "$home" Down Enter
require_pane_text "$home" '● Live'
require_pane_text "$home" 'esc to interrupt'
keys "$home" Escape
both 'Conversation interrupted'
dump "interrupted from the visitor" "$(pane "$owner")"
keys "$owner" C-d
both 'C O N T E X T'
keys "$home" C-d
both 'Conversation interrupted'

# Closing the owner must never send a late Enter to the home draft.
tmux kill-session -t "$owner"
require_pane_text "$home" 'Session disconnected'
type_text "$home" 'hello retry'
keys "$home" Enter
require_pane_text "$home" 'Session disconnected'
keys "$home" Escape
require_pane_text "$home" "h home"
keys "$home" h
require_pane_text "$home" 'my local draft'
expect_lacks "$(pane "$home")" -F 'esc to interrupt' "a key for a lost session submitted the home draft"
expect_lacks "$(pane "$home")" -F 'shared drafXt' "the owner’s transcript leaked into home"
# Exactly one recording including the shared prompt, even with a second
# interactive process issuing the Enter.
records="$(find "$SMOKE_SESSIONS" -name 'rollout-*.jsonl' -type f)"
expect_eq "$(grep -c . <<<"$records")" 1 'a shared turn created a second rollout'
expect_eq "$(grep -cF 'shared drafXt + pasted 界' "$records")" 1 'the shared draft was not sent exactly once'
