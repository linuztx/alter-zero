#!/usr/bin/env bash
# Phase 179 — the ← agents overview switches the screen between running sessions

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The ← agents overview (docs/agents/agents-overview.md): codex's
# `← for agents`, over alter-zero's one lead and its subagents. Two
# background agents launch and keep running (the demo never settles them).
# The footer offers `← for agents`; ← on the empty composer opens the page in
# the composer's place — `main` and each agent over what it is doing, the
# highlight on the session in view — and a paste into it waits nowhere.
# ↓ Enter switches the screen into an agent's session; Alt+→ and Alt+← step
# straight to the next and previous session, wrapping through `main`; ← from
# inside an agent's view opens the page on that agent, and Enter on `main`
# brings the screen back. Esc closes the page and gives ← back to the footer.
S179="${S}_agentsoverview"
WORK="$(work_dir agents)"
launch -c "$WORK" "$S179" 100 44 "$APP_ABS"
submit "$S179" "call background agents for the weather"
launched="$(wait_summaries 20 "$S179" 1)" || fail "the background agents turn never settled"
dump "background agents launched" "$launched"
expect_has "$launched" -F "2 background agents launched" "the background launch cell never committed"

offered="$(wait_pane 5 "$S179" -F "← for agents")" ||
	fail "the footer never offered ← for agents with two agents running"
dump "the footer offers the page" "$offered"

keys "$S179" Left
page="$(wait_pane 5 "$S179" -F "↑/↓ to select · Enter to view · Esc to close")" ||
	fail "← on the empty composer did not open the agents overview"
dump "the overview, open on main" "$page"
expect_has "$page" -E "^  Agents$" "the page has no Agents title"
expect_has "$page" -F "2 agents · 2 running" "the page does not count the running agents"
expect_has "$page" -F "❯ ● main" "the highlight does not open on the session in view (main)"
expect_has "$page" -F "⎿  Idle" "main's row does not say the lead is idle"
expect_has "$page" -F "◯ general-purpose  Fetch current weather and time in Warsaw" "the Warsaw agent is not listed"
expect_has "$page" -F "◯ general-purpose  Fetch current weather and time in Manila" "the Manila agent is not listed"
expect_has "$page" -F "⎿  Initializing…" "an agent's activity row is missing"
expect_lacks "$page" -F "← for agents" "the footer hint stayed while the page replaced the footer"

# A paste has nothing to land in: it must not wait in the draft underneath.
tmux set-buffer -b s179 "pasted-into-the-page"
tmux paste-buffer -p -b s179 -t "$S179"
keys "$S179" Down
agent_row="$(wait_pane 5 "$S179" -F "❯ ◯ general-purpose  Fetch current weather and time in Warsaw")" ||
	fail "↓ did not move the highlight onto the first agent"
dump "the highlight on the Warsaw agent" "$agent_row"
expect_has "$agent_row" -F "x to stop · Esc to close" "the agent row's hint does not offer x to stop"

keys "$S179" Enter
viewing="$(wait_pane 5 "$S179" -F "◯ main")" || fail "Enter did not switch the screen into the agent's session"
dump "inside the Warsaw agent's session" "$viewing"
expect_has "$viewing" -F "● general-purpose  Fetch current weather and time in Warsaw" "the roster does not mark the Warsaw agent as the session in view"
expect_lacks "$viewing" -F "Esc to close" "the page stayed open after the switch"
expect_lacks "$viewing" -F "pasted-into-the-page" "the paste into the page reached the composer"

keys "$S179" M-Right
next="$(wait_pane 5 "$S179" -F "● general-purpose  Fetch current weather and time in Manila")" ||
	fail "Alt+→ did not switch to the next session"
dump "Alt+→ to the Manila agent" "$next"
keys "$S179" M-Right
wrapped="$(wait_pane 5 "$S179" -F "● main")" || fail "Alt+→ past the last agent did not wrap to main"
dump "Alt+→ wrapped to main" "$wrapped"
keys "$S179" M-Left
back="$(wait_pane 5 "$S179" -F "● general-purpose  Fetch current weather and time in Manila")" ||
	fail "Alt+← from main did not wrap to the last agent"
dump "Alt+← wrapped back to the Manila agent" "$back"

keys "$S179" Left
inside="$(wait_pane 5 "$S179" -F "❯ ● general-purpose  Fetch current weather and time in Manila")" ||
	fail "← inside an agent's view did not open the page on that agent"
dump "the overview, open inside the Manila agent's view" "$inside"
keys "$S179" Up Up
on_main="$(wait_pane 5 "$S179" -F "❯ ◯ main")" || fail "↑ did not walk the highlight back to main"
keys "$S179" Enter
home="$(wait_pane 5 "$S179" -F "● main")" || fail "Enter on main did not bring the screen back"
dump "back in the main conversation" "$home"
expect_lacks "$home" -F "Esc to close" "the page stayed open after switching back"
expect_has "$on_main" -F "↑/↓ to select · Enter to view · Esc to close" "main's hint offers a key it does not have"

keys "$S179" Left
wait_for 5 "$S179" -F "Esc to close" || fail "← did not reopen the page"
keys "$S179" Escape
closed="$(wait_pane 5 "$S179" -F "← for agents")" || fail "Esc did not close the page and give ← back to the footer"
dump "the page closed" "$closed"
expect_lacks "$closed" -F "Esc to close" "the page is still painted after Esc"
tmux kill-session -t "$S179" 2>/dev/null
note "the ← agents overview — open, switch, Alt+←/→, back, close"
