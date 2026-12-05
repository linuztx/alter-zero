#!/usr/bin/env bash
# Phase 179 — the agents overview (← for agents) and the session switch

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The agents overview (docs/agents/agents-overview.md), over the demo's two
# background agents, which keep running until stopped. With them on the
# roster the footer ends `· ← for agents` (in a short `~/work` cwd: the hint
# is the footer's tail). ← on the empty composer opens the page in place of
# the composer — the title over `2 agents · 2 running`, each session as the
# roster draws it (`❯ ● main`, each agent with its elapsed time) over the
# live tree's `⎿` row (`Ready` on main, `Initializing…` on an agent), the
# Alt+←/→ line and the hint, no footer under it. ↓ moves the `❯` onto the
# Warsaw agent (the hint gains `x to stop`) and Enter switches the screen to
# its session: a
# purge rebuild from ITS transcript, which opens on its own prompt, with the
# roster's filled bullet on its row. Alt+→ steps to the next agent and Alt+→
# again wraps to main, each a rebuild from that session's transcript; Alt+B
# (the macOS spelling of Alt+←) steps back to the last agent. ← there opens
# the page on that agent, the session in view; a paste lands nowhere; Esc
# closes the page and stays where it is.
S179="${S}_agentsoverview"
ELAPSED_RE='([0-9]+m )?[0-9]+s' # an agent row's runtime, as the roster prints it
launch -c "$(work_dir)" "$S179" 100 44 "$APP_ABS"
submit "$S179" "call background agents for the weather"
wait_for 30 "$S179" -E "^$SUMMARY_RE" || fail "the launching turn never settled"
launched="$(wait_pane 5 "$S179" -F "← for agents")" ||
	fail "the footer never offered ← for agents"
dump "two background agents running — the footer offers the page" "$launched"

keys "$S179" Left
opened="$(wait_pane 5 "$S179" -F "↑/↓ to select · Enter to switch · Esc to close")" ||
	fail "← did not open the agents overview"
dump "← — the agents overview" "$opened"

keys "$S179" Down
on_warsaw="$(wait_pane 5 "$S179" -E "^  ❯ ◯ general-purpose  Fetch current weather and time in Warsaw $ELAPSED_RE$")" ||
	fail "↓ did not move the ❯ onto the Warsaw agent"
dump "↓ — the ❯ on the Warsaw agent" "$on_warsaw"

keys "$S179" Enter
warsaw="$(wait_pane 5 "$S179" -F "Warsaw, Poland")" ||
	fail "Enter did not switch the screen to the Warsaw agent's session"
dump "Enter — the Warsaw agent's session" "$warsaw"

keys "$S179" M-Right
manila="$(wait_pane 5 "$S179" -F "Manila, Philippines")" ||
	fail "Alt+→ did not step to the Manila agent's session"
dump "Alt+→ — the next agent's session" "$manila"

keys "$S179" M-Right
main="$(wait_pane 5 "$S179" -F "❯ call background agents for the weather")" ||
	fail "Alt+→ on the last agent did not wrap to the main session"
dump "Alt+→ again — wrapped to main" "$main"

keys "$S179" M-b
back="$(wait_pane 5 "$S179" -F "Manila, Philippines")" ||
	fail "Alt+B on main did not step back to the last agent's session"
dump "Alt+B — back to the last agent" "$back"

keys "$S179" Left
reopened="$(wait_pane 5 "$S179" -F "x to stop · Esc to close")" ||
	fail "← inside an agent's session did not open the page"
dump "← inside the Manila agent's session — the page opens on it" "$reopened"

tmux set-buffer -- "pasted-into-the-page"
tmux paste-buffer -p -t "$S179"
keys "$S179" Escape
closed="$(wait_pane 5 "$S179" -E '^❯[[:space:]]*$')" ||
	fail "Esc did not close the page back to an empty composer"
dump "a paste, then Esc — the page closed, still on Manila" "$closed"
tmux kill-session -t "$S179" 2>/dev/null

note "← for agents — the page, the switch, Alt+←/→"
expect_has "$launched" -F "2 background agents launched (↓ to manage · ctrl+o to expand)" "the demo did not launch its two background agents"
expect_has "$launched" -E "dummy_model_name · .*· ← for agents" "the hint is not the footer's last segment"
expect_has "$opened" -E "^  Agents$" "the page has no title"
expect_has "$opened" -E "^  2 agents · 2 running$" "the page does not count its running agents"
expect_has "$opened" -E "^  ❯ ● main$" "the ❯ did not open on main, the session in view"
expect_has "$opened" -E "^      ⎿  Ready$" "main is not reported ready between turns"
expect_has "$opened" -E "^    ◯ general-purpose  Fetch current weather and time in Warsaw $ELAPSED_RE$" "the Warsaw agent is not listed as the roster lists it"
expect_has "$opened" -E "^    ◯ general-purpose  Fetch current weather and time in Manila $ELAPSED_RE$" "the Manila agent is not listed as the roster lists it"
expect_has "$opened" -E "^      ⎿  Initializing…$" "an agent's entry does not say what it is doing"
expect_has "$opened" -F "Alt+← / Alt+→ step through these sessions from the composer." "the page does not teach the cycling keys"
expect_lacks "$opened" -F "dummy_model_name ·" "the footer is still drawn under the page"
expect_has "$on_warsaw" -F "↑/↓ to select · Enter to switch · x to stop · Esc to close" "the hint does not offer x on a running agent"
expect_lacks "$warsaw" -F "❯ call background agents for the weather" "the switch to Warsaw left the main conversation on screen"
expect_lacks "$warsaw" -F "Enter to switch" "the page did not close on the switch"
expect_has "$warsaw" -E "^  ● general-purpose  Fetch current weather and time in Warsaw" "the roster does not mark Warsaw as the session in view"
expect_lacks "$manila" -F "Warsaw, Poland" "Alt+→ left Warsaw's transcript on screen"
expect_has "$manila" -E "^  ● general-purpose  Fetch current weather and time in Manila" "the roster does not mark Manila as the session in view"
expect_lacks "$main" -F "Manila, Philippines" "the wrap to main left Manila's transcript on screen"
expect_has "$main" -E "^  ● main" "the roster does not mark main as the session in view"
expect_lacks "$back" -F "❯ call background agents for the weather" "Alt+B left the main conversation on screen"
expect_has "$reopened" -E "^  ❯ ● general-purpose  Fetch current weather and time in Manila $ELAPSED_RE$" "the page did not open on the session in view"
expect_has "$closed" -F "Manila, Philippines" "Esc switched away from the Manila agent"
expect_lacks "$closed" -F "pasted-into-the-page" "a paste on the page reached the composer"
expect_has "$closed" -F "← for agents" "the hint did not come back with the composer"
smoke_finish
