#!/usr/bin/env bash
# Phase 193 — ← and /agents switch between Main, live agents and saved chats
#
# The agent command center (docs/agents/agent-center.md) owns the alternate
# screen, not the draft's cursor keys. Walk it from an empty conversation,
# through help, a resize and a filter, then with all three kinds of task at
# once. Phase 54's background demo leaves both agents running indefinitely:
# visit a saved chat, switch back to the still-live roster, then /clear and
# find the same saved chat again by search.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S193="${S}_agentcenter"
A193_HINT="${FOOTER_RE}.*← for agents"
A193_TITLE="Agent command center"
A193_SAVED="juniper table"
A193_LEAD="call background agents for the weather"
A193_AGENT="Fetch current weather and time in Warsaw"

# A known gauge leaves room for the invitation at 100 columns but not 48.
# Both demo turns need only their settled rows, not a particular chunk pace.
launch -c "$(work_dir)" "$S193" 100 26 "env ALTER_ZERO_CONTEXT_WINDOW=100000 ALTER_ZERO_CHUNK_DELAY_MS=2 $APP_ABS"
start="$(wait_pane 5 "$S193" -E "$A193_HINT")" || fail "the empty model row never offered ← for agents"
dump "the empty composer" "$start"
expect_eq "$(count_bare_prompts "$start")" 1 "the session did not start with one empty composer"

type_text "$S193" "ac"
draft="$(wait_pane 5 "$S193" -xF "❯ ac")" || fail "the draft did not appear"
dump "a draft takes the hint away" "$draft"
expect_has "$draft" -E "$FOOTER_RE" "a draft displaced the whole model row"
expect_lacks "$draft" -F "← for agents" "the invitation stayed up with a draft"
keys "$S193" Left b
edited="$(wait_pane 5 "$S193" -xF "❯ abc")" || fail "← did not move the cursor between a and c"
dump "← edits a nonempty draft" "$edited"
expect_lacks "$edited" -F "$A193_TITLE" "← opened the center with a draft"
keys "$S193" End C-u
wait_for 5 "$S193" -E "$A193_HINT" || fail "emptying the draft did not restore the invitation"

keys "$S193" Left
empty="$(wait_pane 5 "$S193" -F "$A193_TITLE")" || fail "← did not open the center before the first turn"
dump "← at 100 columns — just Main" "$empty"
expect_eq "$(tmux display-message -p -t "$S193" '#{alternate_on}')" 1 "the center did not use the alternate screen"
expect_lacks "$empty" -E "$FOOTER_RE" "the inline footer leaked into the center"
for marker in "All 1" "Working 0" "Ready 1" "Inactive 0" "Needs you 0" "› ○ Main" "Task details"; do
	expect_has "$empty" -F "$marker" "the empty center is missing '$marker'"
done
keys "$S193" '?'
help="$(wait_pane 5 "$S193" -F "Task shortcuts")" || fail "? did not open task help"
dump "? — task shortcuts" "$help"
keys "$S193" Escape
wait_for 5 "$S193" -F "$A193_TITLE" || fail "Esc from help did not return to the center"

# Only the compact layout puts the facts at the left inset, not in the
# details column. A wide frame cropped by tmux is not a resize repaint.
tmux resize-window -t "$S193" -x 48 -y 20
narrow="$(wait_pane 5 "$S193" -E '^ +Main · Ready · dummy_model_name$')" || fail "the resize did not move Main's details below the list"
dump "48 columns — compact details" "$narrow"
expect_has "$narrow" -F "› ○ Main" "the resize lost the selection"
expect_lacks "$narrow" -F "Task details" "the narrow center kept its side pane"
keys "$S193" Escape
closed="$(wait_pane 5 "$S193" -F ' 0/100k (0%)')" || fail "Esc did not restore the full gauge at 48 columns"
dump "Esc — no room for the invitation" "$closed"
expect_has "$closed" -E "$FOOTER_RE" "Esc did not restore the model row"
expect_lacks "$closed" -F "← for agents" "the hint crowded the narrow model row"

submit "$S193" "/agents"
wait_for 5 "$S193" -F "$A193_TITLE" || fail "/agents did not reopen the center"
tmux resize-window -t "$S193" -x 140 -y 34
wide="$(wait_pane 5 "$S193" -F "Task details")" || fail "widening did not restore the side pane"
dump "/agents widened — the details pane again" "$wide"
expect_has "$wide" -F "› ○ Main" "/agents did not select Main"
keys "$S193" Tab
filtered="$(wait_pane 5 "$S193" -F "No matching tasks")" || fail "Tab did not filter out ready Main"
dump "Tab — nothing needs attention" "$filtered"
expect_has "$filtered" -F "Ready 1" "the filter changed the count of ready tasks"
expect_lacks "$filtered" -F "› ○ Main" "the filtered list still selects Main"
keys "$S193" Escape
wait_for 5 "$S193" -E "$A193_HINT" || fail "Esc did not restore the wide composer"

# /clear leaves the rollout on disk but drops its roster. Wait for the
# empty gauge, not the prompt that was on screen before the clear too.
a193_clear() {
	submit "$S193" "/clear"
	wait_for 5 "$S193" -F ' 0/100k (0%)' || fail "/clear did not reset the conversation after '$1'"
}
submit "$S193" "$A193_SAVED"
wait_summaries 20 "$S193" 1 -S -80 >/dev/null || fail "the table turn never settled"
a193_clear "$A193_SAVED"
submit "$S193" "$A193_LEAD"
lead="$(wait_summaries 20 "$S193" 1 -S -80)" || fail "the lead never finished launching its agents"
dump "the lead with two background agents" "$lead"
expect_has "$lead" -F "$A193_AGENT" "the background demo never put Warsaw on the roster"

# Expect the same roster both times: leaving the idle, recorded table
# conversation should put it back among the saved chats. Wait for the scan.
a193_roster() {
	local mixed chip status_list
	keys "$S193" Left
	mixed="$(wait_pane 5 "$S193" -E "$A193_SAVED +Inactive")" || fail "the center never listed the table as saved"
	dump "$1" "$mixed"
	for chip in "All 4" "Working 2" "Ready 1" "Inactive 1" "Needs you 0"; do
		expect_has "$mixed" -F "$chip" "the combined list is missing '$chip'"
	done
	awk '/› ○ Main/ {main = NR} /● .*Warsaw +Working/ {first = NR} /● .*Manila +Working/ {second = NR}
	     /○ juniper table +Inactive/ {saved = NR}
	     END {exit !(main && main < first && first < second && second < saved)}' <<<"$mixed" ||
		fail "expected selected Main, then Warsaw, Manila and the inactive chat in that order"

	# Regroup while the saved row is highlighted; the selection must stick.
	keys "$S193" End C-g
	status_list="$(wait_pane 5 "$S193" -F "Group: Status")" || fail "Ctrl+G did not group by status"
	expect_has "$status_list" -F "› ○ $A193_SAVED" "regrouping changed the highlighted task"
}

# With both recordings live, Inactive 0 means nothing until the scan ends.
a193_scanned() {
	parked="$(pane "$S193")"
	has "$parked" -F "$A193_TITLE" && lacks "$parked" -F "Loading saved chats"
}

a193_roster "Main, two working agents and one saved chat"
keys "$S193" Enter
if table="$(wait_pane 5 "$S193" -S -80 -- -F "❯ $A193_SAVED")"; then
	dump "Enter — the table while the agents work" "$table"
	expect_has "$table" -F "$SETTLED_REPLY" "the saved answer did not return"
	expect_lacks "$table" -F "$A193_LEAD" "the lead's transcript leaked into the table"
	keys "$S193" Left
	poll 5 a193_scanned || fail "the table's center never finished loading"
	dump "← — the other chat's whole roster is one live task" "$parked"
	expect_has "$parked" -E "› ○ Main · $A193_SAVED +Ready" "the table is not the current, ready Main"
	expect_has "$parked" -E "^ +● $A193_LEAD +Working" "the parked lead is not Working for its agents"
	for chip in "All 2" "Working 1" "Ready 1" "Inactive 0"; do
		expect_has "$parked" -F "$chip" "the two live chats are missing '$chip'"
	done
	keys "$S193" Down Enter
	live="$(wait_pane 5 "$S193" -S -80 -- -F "❯ $A193_LEAD")" || fail "↓ Enter did not switch back to the lead"
	dump "↓ Enter — the original roster" "$live"
	expect_has "$live" -F "● main" "the lead lost its roster"
	expect_lacks "$live" -F "❯ $A193_SAVED" "the table leaked into the lead"
	a193_roster "both agents still working, the idle table saved again"
else
	dump "Enter on the saved table" "$table"
	fail "Enter did not open '$A193_SAVED' while both agents were working"
fi
keys "$S193" C-g Home
wait_for 5 "$S193" -F "› ○ Main" || fail "Home did not return to Main"
keys "$S193" Down Enter
agent="$(wait_pane 5 "$S193" -F "─ $A193_AGENT ─")" || fail "↓ Enter did not open the first agent's labelled composer"
dump "↓ Enter — Warsaw's own transcript" "$agent"
expect_has "$agent" -F "❯ What is the current weather and time in Warsaw" "the agent's launch prompt is missing"
expect_lacks "$agent" -F "❯ $A193_LEAD" "the lead's transcript leaked into the agent view"
keys "$S193" Left
wait_for 5 "$S193" -F "› ● $A193_AGENT" || fail "← from the agent did not select the viewed task"
keys "$S193" Home Enter
back="$(wait_pane 5 "$S193" -S -80 -- -F "❯ $A193_LEAD")" || fail "Home Enter did not restore the lead's transcript"
dump "← Home Enter — back on Main" "$back"
expect_has "$back" -F "● main" "the roster did not switch back to Main"
expect_lacks "$back" -F "❯ What is the current weather" "the agent's prompt leaked into Main"

# Neither background agent settles by itself. Start fresh before resuming;
# both previous chats should now be inactive, not historical live agents.
a193_clear "$A193_LEAD"
keys "$S193" Left
idle="$(wait_pane 5 "$S193" -F "Inactive 2")" || fail "the idle center did not find both saved chats"
dump "fresh Main and the two saved chats" "$idle"
expect_has "$idle" -F "All 3" "the idle list did not contain exactly Main and two saved chats"
keys "$S193" /
type_text "$S193" "juniper"
search="$(wait_pane 5 "$S193" -F "Search: juniper")" || fail "/ did not take the search query"
dump "/juniper — the older chat selected" "$search"
expect_has "$search" -F "› ○ $A193_SAVED" "search did not select the older chat"
expect_has "$search" -F "All 1" "search did not narrow the list to one task"
expect_has "$search" -F "Inactive 1" "search did not recount inactive chats"
expect_lacks "$search" -F "$A193_LEAD" "search left the unrelated conversation in the list"
keys "$S193" Enter
resumed="$(wait_pane 5 "$S193" -S -80 -- -F "❯ $A193_SAVED")" || fail "Enter did not resume the selected chat"
dump "Enter — the saved exchange inline" "$resumed"
expect_has "$resumed" -F "$SETTLED_REPLY" "the saved answer was not repainted"
expect_has "$resumed" -E "$FOOTER_RE" "resuming did not restore the inline footer"
expect_eq "$(tmux display-message -p -t "$S193" '#{alternate_on}')" 0 "resuming left the alternate screen active"

# Now the lead is the one inactive chat. Prove archive can be cancelled,
# then moves the file for real and leaves only the current conversation.
keys "$S193" Left
wait_for 5 "$S193" -F 'Inactive 1' || fail "the resumed session listed itself"
keys "$S193" End a
wait_for 5 "$S193" -F 'Archive this saved chat?' || fail "archive did not ask first"
keys "$S193" Escape
wait_for 5 "$S193" -F 'a archive' || fail "Esc did not cancel archive"
keys "$S193" a y
archived="$(wait_pane 5 "$S193" -F 'Conversation archived')" || fail "the confirmed archive did not land"
expect_has "$archived" -F 'Inactive 0' "the archived chat was not retired"
expect_eq "$(find "$SMOKE_SESSIONS/archived" -name 'rollout-*.jsonl' | wc -l | tr -d ' ')" 1 "the saved session was not archived on disk"
keys "$S193" C-c
wait_for 5 "$S193" -E "$A193_HINT" || fail "Ctrl+C did not return to the inline composer"
