#!/usr/bin/env bash
# Phase 193g — a live subagent keeps its own draft, queue, table and tools
#
# Follow phases 95 and 101 into the agent view, from another terminal.
# Tab and Alt+Up must operate on the selected agent. Returning to the
# lead conversation must discard the agent's rows on both screens.
# See docs/sessions/command-center.md and docs/agents/agent-view-streaming.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
smoke_live_sessions
owner="${S}_owner"
viewer="${S}_viewer"
live="$LIVE_ENV ALTER_ZERO_STARTUP_DELAY_MS=150 $BIN_ABS"
prompt="launch a subagent that streams a table"

launch -c "$(work_dir lead)" "$owner" 120 54 "$live"
launch -c "$(work_dir viewer)" "$viewer" 87 48 "$live"
keys "$viewer" Left Down Enter
require_text "$viewer" "F6 agents"
submit "$viewer" "$prompt"
require_text "$viewer" "Stream a comparison table"
keys "$viewer" Down Down Enter
require_text "$owner" "Compare four languages"
require_text "$viewer" "Compare four languages"
type_text "$viewer" "follow up live"
require_text "$owner" "❯ follow up live"
keys "$viewer" Tab
require_text "$owner" "  ❯ follow up live"
require_text "$viewer" "  ❯ follow up live"
keys "$owner" M-Up
wait_for 5 "$viewer" -E '^❯ follow up live' || fail "the agent draft was not recalled"
keys "$viewer" Tab
require_text "$owner" "  ❯ follow up live"
keys "$viewer" F6
require_text "$viewer" "All 2"
keys "$viewer" Escape
require_text "$viewer" "Compare four languages"
wait_for 25 "$viewer" -F '│ Python' || fail "the viewer never displayed the agent's streamed table"
for target in "$owner" "$viewer"; do
	wait_for 25 "$target" -E '^❯ follow up live' || fail "the queued agent turn never ran in $target"
	view="$(pane "$target")"
	expect_eq "$(grep -cF '│ Python' <<<"$view")" 1 "the table must appear once in $target"
	for file in languages sources; do
		expect_has "$view" -F "Wrote 3 lines to notes/$file.md" "missing tool output in $target"
	done
done
dump "the attached subagent" "$view"
keys "$viewer" C-o
require_text "$owner" "T R A N S C R I P T"
require_text "$viewer" "T R A N S C R I P T"
require_text "$viewer" "follow up live"
keys "$owner" C-o
require_text "$viewer" "Four rows, one grid."
keys "$viewer" Escape
for target in "$owner" "$viewer"; do
	require_text "$target" "❯ $prompt"
	expect_lacks "$(pane "$target" -S -100)" -F "follow up live" "agent draft leaked into $target's main chat"
done
