#!/usr/bin/env bash
# Phase 193 — the agent command center: ← for agents
#
# ← on an empty composer, or `/agents`, opens the agent command center
# (docs/agents/agent-command-center.md): the conversation and every agent it
# launched, under tabs that sort them by what they are doing. In order:
#   1. with no agent launched, ← on the empty composer opens the page all
#      the same, on `main` alone with `n` to start another conversation,
#      and `/agents` from the palette opens it too;
#   2. background agents put `← for agents` on the roster's `● main` row, and
#      ← opens the page there: `main` highlighted, both agents Working, the
#      tabs counting every row;
#   3. ↓ highlights an agent and shows its detail; x stops it — the red
#      notice commits, the row reads Stopped and its hint offers the clear;
#   4. Tab walks the tabs: Needs you lists nothing, Working no longer
#      lists the stopped agent, and Inactive lists it alone;
#   5. Enter opens the running agent's session view, ← there reopens the
#      page on that agent, and Enter on `main` brings the conversation back.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S193="${S}_agentcenter"
A193_TITLE="Agent command center"
A193_WARSAW="Fetch current weather and time in Warsaw"
A193_MANILA="Fetch current weather and time in Manila"
# An agent's row, highlighted or not, on screen or not, indented under its
# conversation — alternations rather than brackets, which would split the
# multi-byte glyphs outside a UTF-8 locale.
A193_ROW="^  (❯| )   (◯|●) "

# Whether the page has closed.
a193_closed() { lacks "$(pane "$S193")" -F "$A193_TITLE"; }

# Which agents the page lists: 1 (listed) or 0 (not), Warsaw then Manila.
a193_lists() {
	local p
	p="$(pane "$S193")"
	if [ "$1" = 1 ]; then has "$p" -E "$A193_ROW$A193_WARSAW " || return 1; else lacks "$p" -E "$A193_ROW$A193_WARSAW " || return 1; fi
	if [ "$2" = 1 ]; then has "$p" -E "$A193_ROW$A193_MANILA " || return 1; else lacks "$p" -E "$A193_ROW$A193_MANILA " || return 1; fi
}

launch "$S193" 100 40

# 1. Nothing launched: ← on the empty composer opens the page all the same —
# `main` alone, and `n` to start another conversation
# (docs/sessions/background-conversations.md) — and so does `/agents`.
keys "$S193" Left
a193_empty="$(wait_pane 5 "$S193" -F "$A193_TITLE")" || fail "← with no agent did not open the agent command center"
dump "← with no agent" "$a193_empty"
expect_has "$a193_empty" -E '^   All 1   Needs you 0   Working 0   Ready 1   Inactive 0$' "the tabs do not count main alone"
expect_has "$a193_empty" -E '^  ❯ ● main +Ready$' "the page did not open on main"
expect_has "$a193_empty" -F "↑/↓ to select · Enter to view · n to start new · Tab to filter · Esc to close" "main's hint does not offer n to start a conversation"
keys "$S193" Escape
poll 5 a193_closed || fail "Esc did not close the page"
type_text "$S193" "/agents"
wait_for 5 "$S193" -F "Open the agent command center" || fail "the palette never listed /agents"
keys "$S193" Enter
wait_for 5 "$S193" -F "$A193_TITLE" || fail "/agents did not open the agent command center"
keys "$S193" Escape
poll 5 a193_closed || fail "Esc did not close the page /agents opened"

# 2. Background agents, and ← for agents.
submit "$S193" "call background agents for the weather"
a193_settled="$(wait_summaries 30 "$S193" 1)" || fail "the background agents' turn never settled"
dump "background agents launched" "$a193_settled"
expect_has "$a193_settled" -E '^  ● main +← for agents$' "the roster's main row does not offer ← for agents"
keys "$S193" Left
a193_open="$(wait_pane 5 "$S193" -F "$A193_TITLE")" || fail "← did not open the agent command center"
dump "← — the page" "$a193_open"
expect_has "$a193_open" -E '^   All 3   Needs you 0   Working 2   Ready 1   Inactive 0$' "the tabs do not count main and the two running agents"
expect_has "$a193_open" -E '^  ❯ ● main +Ready$' "the page did not open on main"
expect_has "$a193_open" -E "^      ◯ $A193_WARSAW +Working +[0-9]" "the Warsaw agent is not listed as working"
expect_has "$a193_open" -E "^      ◯ $A193_MANILA +Working +[0-9]" "the Manila agent is not listed as working"
expect_has "$a193_open" -F "↑/↓ to select · Enter to view · n to start new · Tab to filter · Esc to close" "main's hint is not the spoken one without x"

# 3. An agent's detail, and x.
keys "$S193" Down
a193_agent="$(wait_pane 5 "$S193" -E "^  ❯   ◯ $A193_WARSAW")" || fail "↓ did not highlight the first agent"
dump "↓ — an agent highlighted" "$a193_agent"
expect_has "$a193_agent" -E '^    general-purpose agent' "the agent's detail does not name its type"
expect_has "$a193_agent" -F "Task: What is the current weather and time in Warsaw" "the agent's detail does not show its task"
expect_has "$a193_agent" -F "↑/↓ to select · Enter to view · x to stop · n to start new · Tab to filter · Esc to close" "a running agent's hint does not offer x to stop"
type_text "$S193" "x"
a193_stopped="$(wait_pane 5 "$S193" -E "^  ❯   ◯ $A193_WARSAW +Stopped")" || fail "x did not stop the highlighted agent"
dump "x — stopped" "$a193_stopped"
expect_has "$a193_stopped" -F "Stopped by you" "the stopped agent's detail does not say who stopped it"
expect_has "$a193_stopped" -F "x to clear" "the stopped agent's hint does not offer the clear"
wait_for 5 "$S193" -S -100 -- -F "Agent \"$A193_WARSAW\" was stopped by user" ||
	fail "the stop's notice never committed"

# 4. The tabs: Needs you, Working, then Ready, then Inactive.
keys "$S193" Tab
poll 5 a193_lists 0 0 || fail "the Needs you tab lists an agent"
wait_for 5 "$S193" -F "Nothing needs you" || fail "the empty Needs you tab does not say so"
keys "$S193" Tab
poll 5 a193_lists 0 1 || fail "the Working tab still lists the stopped agent, or lost the running one"
dump "Tab Tab — Working" "$(pane "$S193")"
keys "$S193" Tab Tab
poll 5 a193_lists 1 0 || fail "the Inactive tab does not list the stopped agent alone"
dump "Tab Tab — Inactive" "$(pane "$S193")"
keys "$S193" Tab
poll 5 a193_lists 1 1 || fail "All does not list both agents again"

# 5. Into the running agent's view and back out through the page.
keys "$S193" End Enter
wait_for 5 "$S193" -F "❯ What is the current weather and time in Manila" ||
	fail "Enter did not open the running agent's session view"
a193_view="$(wait_pane 5 "$S193" -E '^  ◯ main +← for agents$')" || fail "the agent's view does not offer ← for agents"
dump "Enter — the agent's view" "$a193_view"
expect_lacks "$a193_view" -F "$A193_TITLE" "opening the agent left the page open"
keys "$S193" Left
a193_again="$(wait_pane 5 "$S193" -E "^  ❯   ● $A193_MANILA +Working")" || fail "← in the agent's view did not reopen the page on that agent"
dump "← in the agent's view" "$a193_again"
expect_has "$a193_again" -E '^    ◯ main +' "main is not listed beside the agent on screen"
keys "$S193" Home Enter
wait_for 5 "$S193" -S -200 -- -F "background agents launched" ||
	fail "Enter on main did not bring the main conversation back"
a193_back="$(pane "$S193")"
dump "Enter on main — the conversation" "$a193_back"
expect_lacks "$a193_back" -F "$A193_TITLE" "Enter on main left the page open"
expect_has "$a193_back" -E '^  ● main +← for agents$' "the roster does not mark main as the conversation on screen"
tmux kill-session -t "$S193" 2>/dev/null
