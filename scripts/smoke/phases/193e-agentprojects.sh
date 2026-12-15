#!/usr/bin/env bash
# Phase 193e — group worktrees and check the selected conversation through a clear
#
# The two checkouts share a git directory just like the fixtures in
# src/tui/git_info.rs. Before attaching, a replacement chat needs review.
# Once attached, a visitor follows the owner's /clear and can use /agents
# to return home (docs/sessions/agent-center.md).

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
export ALTER_ZERO_AGENT_CENTER=1

home="${S}_home"
owner="${S}_owner"
third="${S}_third"
project="$(work_dir project)"
linked="$(work_dir linked)"
mkdir -p "$project/.git/worktrees/linked"
printf 'ref: refs/heads/main\n' >"$project/.git/HEAD"
printf 'ref: refs/heads/topic\n' >"$project/.git/worktrees/linked/HEAD"
printf '../..\n' >"$project/.git/worktrees/linked/commondir"
printf 'gitdir: %s/.git/worktrees/linked\n' "$project" >"$linked/.git"

launch -c "$linked" "$owner" 96 28 "$APP_ABS"
launch -c "$project" "$home" 116 28 "$APP_ABS"
type_text "$home" 'home still here'
keys "$home" C-g
require_pane_text "$home" 'All 2'
require_pane_text "$home" '~/project  2'
keys "$home" Down
require_pane_text "$home" 'topic'
dump "two checkouts of one project" "$(pane "$home")"
keys "$home" C-g
require_pane_text "$home" 'Group: Directory'
require_pane_text "$home" '~/linked  1'
require_pane_text "$home" '~/project  1'
require_pane_text "$home" 'topic'
submit "$owner" /clear
require_pane_text "$home" 'Selection changed'
keys "$home" Enter
require_pane_text "$home" 'Selection changed'
keys "$home" Escape
require_pane_text "$home" 'enter open'
keys "$home" Enter
require_pane_text "$home" '● Live'
require_pane_text "$home" '~/linked'

# Have the visitor start a fresh conversation. The next discovery must
# recognize the replacement it is already controlling. A third terminal
# proves that we are looking at a fresh scan, even on a very fast switch.
submit "$home" /clear
type_text "$home" 'shared again'
require_pane_text "$owner" 'shared again'
keys "$owner" C-u
require_pane_text "$home" '← for agents'
launch -c "$(work_dir third)" "$third" 84 24 "$APP_ABS"
submit "$home" /agents
require_pane_text "$home" 'All 3'
fresh="$(pane "$home")"
dump "after the shared clear" "$fresh"
expect_lacks "$fresh" -F 'Selection changed' 'the visitor did not follow a shared clear'
expect_lacks "$(pane "$owner")" -F 'Agent command center' 'the visitor switched the owner'
keys "$home" h
require_pane_text "$home" 'home still here'
