#!/usr/bin/env bash
# Phase 193 — the agent command center: ← for agents, /agents
#
# The agent command center (docs/agents/command-center.md) lists the
# conversation and the agents it started, in the composer's place. In order:
#   1. once a turn has launched background agents, the roster's `● main` row
#      offers `← for agents`, and ← on the empty composer opens the page on
#      main: its title, its tabs, a row per session, main's first message
#      under the list and a hint with no `x`;
#   2. ↓ highlights an agent — its facts under the list, `x to stop` in the
#      hint — and `x` stops it with the page still open: its row reads
#      Stopped and the hint offers the clear;
#   3. Enter on the other agent opens its session view, and ← there opens
#      the page on that agent, its bullet filled as the session in view;
#   4. Enter on main takes the screen back to the main conversation;
#   5. /agents opens it too; Tab walks the filters to Inactive, which says it
#      is empty — with no other conversation live and none saved in this
#      directory; Esc closes it and the composer comes back.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S193="${S}_agentcenter"
A193_TITLE="Agent command center"
A193_KIND="general-purpose  Fetch current weather and time in"
A193_WARSAW="Fetch current weather and time in Warsaw"
A193_MANILA="Fetch current weather and time in Manila"

launch "$S193" 100 40

# 1. Background agents, then ← on the empty composer.
submit "$S193" "call background agents for the weather"
wait_for 20 "$S193" -F "2 background agents launched" || fail "the background agents never launched"
wait_summaries 20.1 "$S193" 1 >/dev/null || fail "the turn that launched them never settled"
a193_roster="$(wait_pane 20 "$S193" -E '^  ● main +← for agents$')" || fail "the roster's main row does not offer ← for agents"
dump "the roster offers ← for agents" "$a193_roster"
keys "$S193" Left
a193_open="$(wait_pane 5 "$S193" -F "$A193_TITLE")" || fail "← did not open the command center"
dump "← — the command center, on main" "$a193_open"
expect_has "$a193_open" -F "This conversation, its agents and the others here. Enter switches to one." "the subtitle is missing"
expect_has "$a193_open" -E '^ +All \(3\) +Needs you \(0\) +Working \([0-9]\) +Ready \([0-9]\) +Inactive \(0\)' "the tab strip does not count main and both agents"
expect_has "$a193_open" -E '^  ❯ ● main +call background agents for the weather +Ready' "the page did not open on main, the session in view"
expect_eq "$(printf '%s\n' "$a193_open" | grep -cF "$A193_KIND")" "2" "the page does not list both agents"
expect_has "$a193_open" -E '^  ↑/↓ to select · Enter to view · Tab to filter · Esc to close$' "main's hint offers a key it does not take"
expect_lacks "$a193_open" -E "$FOOTER_RE" "the footer stayed under the page"

# 2. ↓ onto the Warsaw agent; x stops it, the page still open.
keys "$S193" Down
a193_agent="$(wait_pane 5 "$S193" -E "^  ❯ ◯ $A193_WARSAW|^  ❯ ◯ general-purpose  $A193_WARSAW")" || fail "↓ did not highlight the first agent"
dump "↓ — the first agent" "$a193_agent"
expect_has "$a193_agent" -E '^  Agent [a-z0-9]+( · |$)' "the agent's facts row is missing"
expect_has "$a193_agent" -F "Enter to view · x to stop" "a working agent's hint does not offer the stop"
keys "$S193" x
a193_stopped="$(wait_pane 10 "$S193" -E "$A193_WARSAW +Stopped")" || fail "x did not stop the highlighted agent"
dump "x — stopped, the page still open" "$a193_stopped"
expect_has "$a193_stopped" -F "$A193_TITLE" "x closed the page"
expect_has "$a193_stopped" -F "Stopped before it finished" "the stopped agent's details do not say so"
expect_has "$a193_stopped" -F "x to clear" "the stopped agent's hint does not offer the clear"

# 3. Enter on the Manila agent: its session view; ← there opens on it.
keys "$S193" Down
wait_for 5 "$S193" -E "^  ❯ ◯ general-purpose  $A193_MANILA" || fail "↓ did not highlight the second agent"
keys "$S193" Enter
a193_view="$(wait_pane 10 "$S193" -F "What is the current weather and time in Manila")" || fail "Enter did not open the agent's session view"
dump "Enter — the agent's session view" "$a193_view"
expect_lacks "$a193_view" -F "$A193_TITLE" "the page stayed open over the session view"
expect_has "$a193_view" -E "$A193_MANILA ─\$" "the composer's rule does not name the agent in view"
keys "$S193" Left
a193_reopen="$(wait_pane 5 "$S193" -F "$A193_TITLE")" || fail "← in the session view did not open the command center"
dump "← in the session view — the page, on that agent" "$a193_reopen"
expect_has "$a193_reopen" -E "^  ❯ ● general-purpose  $A193_MANILA" "the page did not open on the agent in view"
expect_has "$a193_reopen" -E '^    ◯ main ' "main is not listed as out of view"

# 4. Home onto main, Enter: back to the main conversation.
keys "$S193" Home
wait_for 5 "$S193" -E '^  ❯ ◯ main ' || fail "Home did not highlight main"
keys "$S193" Enter
a193_main="$(wait_pane 10 "$S193" -E "$FOOTER_RE")" || fail "Enter on main did not bring the composer back"
dump "Enter on main — the main conversation" "$a193_main"
expect_lacks "$a193_main" -F "$A193_TITLE" "Enter on main left the page open"
expect_has "$a193_main" -F "2 background agents launched" "Enter on main did not take the screen back to the main conversation"
expect_lacks "$a193_main" -F "What is the current weather and time in Manila" "the agent's session is still on screen"

# 5. /agents; Tab past Needs you, Working and Ready to Inactive; Esc.
type_text "$S193" "/agents"
wait_for 5 "$S193" -F "Open the agent command center" || fail "the palette never listed /agents"
keys "$S193" Enter
wait_for 5 "$S193" -F "$A193_TITLE" || fail "/agents did not open the command center"
keys "$S193" Tab Tab Tab Tab
a193_inactive="$(wait_pane 5 "$S193" -F "No inactive sessions")" || fail "Tab did not walk the filters to an empty Inactive"
dump "/agents, Tab ×4 — Inactive" "$a193_inactive"
expect_lacks "$a193_inactive" -F "$A193_KIND" "the Inactive filter lists agents still on the roster"
expect_has "$a193_inactive" -E '^  Tab to filter · Esc to close$' "an empty filter's hint offers keys with nothing to act on"
keys "$S193" Escape
a193_closed="$(wait_pane 5 "$S193" -E "$FOOTER_RE")" || fail "Esc did not close the command center"
dump "Esc — closed" "$a193_closed"
expect_lacks "$a193_closed" -F "$A193_TITLE" "Esc left the page open"
expect_has "$a193_closed" -E '^❯ *$' "the empty composer did not come back"
tmux kill-session -t "$S193" 2>/dev/null
