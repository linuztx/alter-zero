#!/usr/bin/env bash
# Phase 179 — ← for agents: live sessions side by side, switched between while they work

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Several top-level conversations run in one alter-zero at once
# (docs/sessions/live-sessions.md). Each is a whole session, and only the one
# on screen draws. One app is driven through all of it:
#
# - the footer's `← for agents` door on an empty composer, gone over a draft;
# - `←` opening the Agents page; `Alt+→` with nowhere to go;
# - `/new` mid-turn: a second agent goes on screen while the first works on,
#   and the switch purge-rebuilds the screen, so none of the first agent's
#   rows are left behind;
# - the parked agent's turn finishing out of sight: its `working` row, the
#   `finished` toast, its `done` row;
# - switching back: the rebuild shows the turn that finished while parked;
# - a permission prompt raised by a parked agent: the `needs input` toast and
#   row, and the settle guard, which drops a key typed straight after the
#   switch so it cannot answer the prompt the switch revealed;
# - `x` on the page: a waiting agent ends on the second press only;
# - quitting with an agent still working: the warning, then the exit's
#   `--resume` line for every agent that recorded a conversation, the one on
#   screen first.
#
# The demo turns start 2.5s after the submit, the window in which an agent is
# parked mid-turn, and then stream fast, so a parked turn finishes within
# seconds.

S179="${S}_agents"
WORK="$(work_dir agents)"
AGENTS_APP="env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=2500 ALTER_ZERO_CHUNK_DELAY_MS=5 $BIN_ABS"
# The pane must outlive the app to show what it prints after restoring the
# terminal (Phase 61's wrapper).
launch -c "$WORK" "$S179" 100 30 "$AGENTS_APP; echo AGENTS_APP_EXITED; sleep 60"

# ---- the door ----
door="$(wait_pane 5 "$S179" -F '· ← for agents')"
dump "the footer on an empty composer" "$door"
expect_has "$door" -E 'dummy_model_name · .* · ← for agents' "the footer does not offer '← for agents' on an empty composer"
type_text "$S179" "draft"
drafted="$(wait_pane 5 "$S179" -F '❯ draft')"
dump "the footer over a draft" "$drafted"
expect_lacks "$drafted" -F '← for agents' "the door is still offered over a draft"
# With a draft, ← is the cursor's: no page opens.
keys "$S179" Left
sleep 0.3
expect_lacks "$(pane "$S179")" -F 'esc close' "← opened the Agents page over a draft"
keys "$S179" C-c # clears the draft
wait_for 5 "$S179" -F '· ← for agents' || fail "the door did not come back once the draft was cleared"

keys "$S179" Left
page="$(wait_pane 5 "$S179" -F 'esc close')"
dump "← on the empty composer: the Agents page" "$page"
expect_has "$page" -E '^  Agents *$' "the page has no 'Agents' title"
expect_has "$page" -E '❯ 1\. New agent \(current\) +ready *$' "the page does not list this agent as the current, ready one"
expect_has "$page" -F '↑↓ navigate  enter switch  n new  x end  esc close' "the page's key hint is missing"
keys "$S179" Escape
wait_for 5 "$S179" -F '· ← for agents' || fail "Esc did not close the page back to the composer"

keys "$S179" M-Right
alone="$(wait_pane 5 "$S179" -F 'No other agents running')"
dump "Alt+→ with one agent" "$alone"
expect_has "$alone" -F 'No other agents running — /new starts one' "Alt+→ with one agent did not say there is nowhere to go"

# ---- /new mid-turn ----
submit "$S179" "a table please"
wait_for 5 "$S179" -F 'esc to interrupt' || fail "the first agent's turn never started"
submit "$S179" "/new"
second="$(wait_pane 5 "$S179" -F '· ← 2 agents')"
dump "/new mid-turn: the second agent on screen" "$second"
expect_has "$second" -F "$HEADER_MARK" "the new agent's screen has no banner"
expect_has "$second" -E '^❯ *$' "the new agent's composer is not empty and ready"
expect_lacks "$second" -F 'esc to interrupt' "the first agent's running turn is drawn on the second agent's screen"
expect_lacks "$(pane "$S179" -S -200)" -F '❯ a table please' "the switch left the first agent's rows on screen or in scrollback"

keys "$S179" Left
working="$(wait_pane 5 "$S179" -E '1\. a table please +working *$')"
dump "the page while the parked agent works" "$working"
expect_has "$working" -E '1\. a table please +working *$' "the parked agent's row does not say it is working"
expect_has "$working" -E '❯ 2\. New agent \(current\) +ready *$' "the new agent is not the current row"
keys "$S179" Escape

finished="$(wait_pane 15 "$S179" -F 'Agent 1 finished — /agents to switch')"
dump "the parked agent's turn finished out of sight" "$finished"
expect_has "$finished" -F 'Agent 1 finished — /agents to switch' "no toast said the parked agent finished"
keys "$S179" Left
done_page="$(wait_pane 5 "$S179" -E '1\. a table please +done *$')"
dump "the page after the parked turn finished" "$done_page"
expect_has "$done_page" -E '1\. a table please +done *$' "the finished parked agent's row is not 'done'"

# ---- switching back ----
keys "$S179" Up Enter
back="$(wait_pane 5 "$S179" -S -200 -- -F '❯ a table please')"
dump "switched back: the rebuilt first agent" "$back"
expect_has "$back" -E "^$SUMMARY_RE" "the rebuild does not show the turn that finished while parked"
expect_has "$back" -F 'Two commands away' "the rebuild lost the parked turn's reply"
expect_has "$back" -F '· ← 2 agents' "the footer lost the roster across the switch"
keys "$S179" Left
seen="$(wait_pane 5 "$S179" -F 'esc close')"
dump "the page after looking at the finished agent" "$seen"
expect_has "$seen" -E '❯ 1\. a table please \(current\) +ready *$' "the agent just looked at is still marked done"
keys "$S179" Escape

# ---- a parked agent's permission prompt, and the settle guard ----
keys "$S179" M-Right
wait_for 5 "$S179" -F '· ← 2 agents' || fail "Alt+→ did not switch to the second agent"
expect_lacks "$(pane "$S179" -S -200)" -F '❯ a table please' "Alt+→ did not rebuild the screen as the second agent's"
submit "$S179" "permission please"
wait_for 5 "$S179" -F 'esc to interrupt' || fail "the second agent's turn never started"
keys "$S179" M-Left
asking="$(wait_pane 10 "$S179" -F 'Agent 2 needs your input — /agents to switch')"
dump "the parked agent asks for permission" "$asking"
expect_has "$asking" -F 'Agent 2 needs your input — /agents to switch' "no toast said the parked agent needs input"
keys "$S179" Left
needs="$(wait_pane 5 "$S179" -E '2\. permission please +needs input *$')"
dump "the page with a parked agent waiting" "$needs"
expect_has "$needs" -E '2\. permission please +needs input *$' "the waiting agent's row does not say it needs input"
# A digit switches, and the `1` typed straight after it must not answer the
# prompt the switch revealed.
keys "$S179" 2 1 Enter
settled="$(wait_pane 5 "$S179" -F 'Do you want to create hello.py?')"
dump "switched into the waiting agent, keys typed at once" "$settled"
expect_has "$settled" -F 'Do you want to create hello.py?' "the switch did not reveal the waiting agent's prompt"
sleep 0.5 # past the settle window (app::SWITCH_SETTLE, 300ms)
expect_has "$(pane "$S179")" -F 'Do you want to create hello.py?' "a key typed straight after the switch answered the revealed prompt"
keys "$S179" 1
written="$(wait_pane 10 "$S179" -F 'Done — the file is written.')"
dump "the prompt answered once the switch had settled" "$written"
expect_has "$written" -F 'Done — the file is written.' "a deliberate answer after the settle window was lost"

# ---- ending a waiting agent: twice ----
wait_for 10 "$S179" -E "^$SUMMARY_RE" || fail "the second agent's turn did not settle"
submit "$S179" "permission please"
wait_for 5 "$S179" -F 'esc to interrupt' || fail "the second agent's next turn never started"
keys "$S179" M-Left
# The page, not the toast: the first prompt's toast may still be up while
# this turn has yet to ask, and an agent at work is ended on the second x too
# ("it is still working").
keys "$S179" Left
wait_for 10 "$S179" -E '2\. permission please +needs input *$' ||
	fail "the parked agent's second prompt never reached the page"
keys "$S179" Down x
armed="$(wait_pane 5 "$S179" -F 'x again to end agent 2')"
dump "x on a waiting agent" "$armed"
expect_has "$armed" -F 'x again to end agent 2 — it is waiting for you' "x on a waiting agent did not ask for a second press"
expect_has "$armed" -E '2\. permission please +needs input *$' "the first x ended the waiting agent"
keys "$S179" x
ended="$(wait_pane 5 "$S179" -F 'Ended agent 2')"
dump "the second x ends it" "$ended"
expect_has "$ended" -F 'Ended agent 2 — /resume brings it back' "ending the agent did not say so"
expect_lacks "$ended" -E '2\. permission please' "the ended agent is still on the page"
keys "$S179" Escape
wait_for 5 "$S179" -F '· ← for agents' || fail "the footer did not go back to one agent"

# ---- quitting with an agent at work ----
submit "$S179" "/new"
wait_for 5 "$S179" -F '· ← 2 agents' || fail "the third agent never started"
submit "$S179" "another table please"
wait_for 5 "$S179" -F 'esc to interrupt' || fail "the third agent's turn never started"
keys "$S179" M-Left
wait_for 5 "$S179" -S -200 -- -F '❯ a table please' || fail "Alt+← did not switch back to the first agent"
keys "$S179" C-c
warned="$(wait_pane 5 "$S179" -F 'still running')"
dump "quitting while another agent works" "$warned"
expect_has "$warned" -F '1 other agent is still running — quit again to stop it' "the quit did not warn about the agent still working"
expect_lacks "$warned" -F 'AGENTS_APP_EXITED' "the first quit did not wait for a second"
keys "$S179" C-c
exited="$(wait_pane 10 "$S179" -S -100 -- -F 'AGENTS_APP_EXITED')"
dump "the second quit: the exit's resume lines" "$exited"
expect_has "$exited" -F 'Resume these sessions with:' "the exit printed no resume lines for the agents"
ids="$(printf '%s\n' "$exited" | sed -n 's/.*--resume \([a-f0-9-]*\).*/\1/p')"
expect_eq "$(printf '%s\n' "$ids" | grep -c .)" "2" "one resume line per agent that recorded a conversation"
first_id="$(printf '%s\n' "$ids" | sed -n 1p)"
third_rollout="$(grep -rl 'another table please' "$SMOKE_SESSIONS" | head -1)"
case "$(basename "${third_rollout:-none}")" in
*"$first_id"*) fail "the agent on screen is not the first resume line" ;;
*) : ;;
esac
case "$(basename "${third_rollout:-none}")" in
*"$(printf '%s\n' "$ids" | sed -n 2p)"*) : ;;
*) fail "the second resume line does not name the agent that was still working" ;;
esac
