#!/usr/bin/env bash
# Phase 146 — collapsed tool groups, and Verbose output unfolding them

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The collapsed tool group (docs/tools/tool-groups.md). Every other phase runs
# with ALTER_ZERO_VERBOSE=1 exported, so its per-call cells stay; this launch
# drops it, so the session comes up in the DEFAULT, where a run of reads,
# searches, listings and shell commands is one cell. The offline `explore`
# demo lists the folder, thinks, searches and reads in one parallel round,
# thinks again, then runs the script — a shell command, which joins the group
# too — and replies, which closes it:
#   - while the reads run, the group's live cell — `Listing 1 directory…
#     (ctrl+o to expand)` over `⎿  $ ls -la` — held open through the thought
#     between the rounds, which opens no `● Thinking…` block of its own: the
#     status line says the model is thinking;
#   - the parallel round's three values take the `⎿` row ONE AFTER ANOTHER,
#     in the order the calls ran — the search, then the file, then the
#     README — each held long enough to read, never jumping to the last;
#   - once the reply starts, ONE settled line above it — `Ran 1 shell
#     command, searched for 1 pattern, read 2 files, listed 1 directory
#     (ctrl+o to expand)` — no cell for any call, and no `Thought for` line
#     for either thought the group held;
#   - Ctrl+O still shows every call whole, and both thoughts' text;
#   - a resize's rebuild paints the same one line (it is derived from history);
#   - /settings → Verbose output → true rebuilds the conversation with a cell
#     per call, and the row persists to settings.json;
#   - and turned back OFF in the middle of a second run, the reads that run
#     already showed as cells become the open group, so it still ends as the
#     one line — never a line for the listing and another for the reads after
#     the switch.
S146="${S}_toolgroups"
APP146="env ${CFG_ENV_NOHIST/ ALTER_ZERO_VERBOSE=1/} ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN"
# The line's clauses alone are wider than the 90 columns the resize below
# leaves, past which the line drops its `(ctrl+o to expand)` first.
CLAUSES146="Ran 1 shell command, searched for 1 pattern, read 2 files, listed 1 directory"
GROUP146="$CLAUSES146 (ctrl+o to expand)"
case "$APP146" in
*ALTER_ZERO_VERBOSE*) fail "the launch string still sets ALTER_ZERO_VERBOSE: $APP146" ;;
esac

launch "$S146" 100 44 "env -u ALTER_ZERO_VERBOSE ${APP146#env }"
submit "$S146" "explore the project for me"

# The live cell, caught a second into the thought between the rounds — long
# enough for its first sentence to have streamed — with the status line's
# clause the one sign of it and no block under the cell. Its bullet blinks,
# so the rows are matched without it.
live="$(wait_pane 15 "$S146" -E "· Thinking for [1-9]")" ||
	fail "the explore demo never reached its thought between the rounds"
dump "captured pane (the open group while the model thinks)" "$live"
expect_has "$live" -F "Listing 1 directory… (ctrl+o to expand)" "the open group's live cell is not up while the model thinks"
expect_has "$live" -F "  ⎿  \$ ls -la" "the live group cell does not name the command it ran"
expect_lacks "$live" -F "Bash(ls -la)" "the listing got a cell of its own"
expect_lacks "$live" -F "Thinking…" "a thinking block opened under the open group"
expect_lacks "$live" -F "One script and a README." "the thought streamed into the strip while the group was open"

# The reads join the group as they run: the parallel round grows its clauses.
grown="$(wait_pane 15 "$S146" -F "Searching for 1 pattern, reading 2 files, listing 1 directory…")" ||
	fail "the parallel round's search and reads never joined the open group"
dump "captured pane (the group after the parallel round)" "$grown"
# …and its values take the row in turn, the first call's first — each held
# long enough to read (docs/tools/tool-groups.md *The hint row*), where the row
# used to jump straight to the round's last call.
wait_for 10 "$S146" -F "  ⎿  \$ grep -rn 'card()' ." ||
	fail "the parallel round's first call (the search) never took the hint row"
stepped="$(wait_pane 5 "$S146" -F "  ⎿  about.py")" ||
	fail "the hint row skipped the parallel round's second call (the read of about.py)"
dump "captured pane (the hint row on the round's second call)" "$stepped"
expect_lacks "$stepped" -F "  ⎿  \$ head -n 20 README.md" "the hint row showed two calls at once"
wait_for 5 "$S146" -F "  ⎿  \$ head -n 20 README.md" ||
	fail "the hint row never reached the parallel round's last call (the README)"

wait_summaries 25 "$S146" 1 >/dev/null || fail "the explore demo never finished"
settled="$(pane "$S146" -S -400)"
dump "captured pane + scrollback (the group closed by the reply)" "$settled"
expect_eq "$(grep -cF "$GROUP146" <<<"$settled")" "1" "the closed group is not exactly one settled line"
for cell in "Bash(ls -la)" "Read(about.py)" "Bash(grep -rn 'card()' .)" "Bash(head -n 20 README.md)" "Bash(python3 about.py)"; do
	expect_lacks "$settled" -F "$cell" "a call inside the group kept a cell of its own: $cell"
done
expect_lacks "$settled" -F "Listing 1 directory" "the open group's live cell was left behind in scrollback"
# Neither thought shows in the conversation — the group held both, and its
# line is all the conversation shows of the run (Ctrl+O has them, below) —
# and the reply that closed the group comes after that line.
expect_eq "$(grep -cE "^ *Thought for [0-9]+s" <<<"$settled")" "0" \
	"a thought the model had while the group was open shows in the conversation"
group_line="$(grep -nF "$GROUP146" <<<"$settled" | head -1 | cut -d: -f1)"
reply_line="$(grep -nF "Found it:" <<<"$settled" | head -1 | cut -d: -f1)"
if [ -z "$group_line" ] || [ -z "$reply_line" ] || [ "$group_line" -ge "$reply_line" ]; then
	fail "the group's line and the reply that closed it are out of order (rows ${group_line:-none}, ${reply_line:-none})"
fi
# The settled line wears no bullet: what is left is a fact about the turn, and
# it starts at the edge, where the turn summary does.
expect_lacks "$settled" -F "● $GROUP146" "the settled group line kept a bullet"
expect_eq "$(grep -cxF "$GROUP146" <<<"$settled")" "1" "the settled group line is not at the edge, where the turn summary starts"

# Ctrl+O shows every call whole — the group is only what the conversation shows.
keys "$S146" C-o
wait_for 5 "$S146" -F "T R A N S C R I P T" || fail "Ctrl+O did not open the transcript"
keys "$S146" Home
sleep 0.4
top="$(pane "$S146")"
keys "$S146" End
sleep 0.4
bottom="$(pane "$S146")"
dump "the transcript, top" "$top"
dump "the transcript, bottom" "$bottom"
for cell in "Bash(ls -la)" "Read(about.py)" "Bash(grep -rn 'card()' .)" "Bash(head -n 20 README.md)" "Bash(python3 about.py)"; do
	expect_has "$top
$bottom" -F "$cell" "Ctrl+O does not expand $cell"
done
# …and both thoughts' text, which the conversation leaves out.
for text in "One script and a README." "card() builds the line, and the README says to run it."; do
	expect_has "$top
$bottom" -F "$text" "Ctrl+O does not show the thought: $text"
done
keys "$S146" q
wait_for 5 "$S146" -E '^❯' || fail "q did not close the transcript"

# A resize rebuilds the conversation from history — the same one line.
tmux resize-window -t "$S146" -x 90 -y 44
sleep 1.0
resized="$(pane "$S146" -S -400)"
dump "captured pane + scrollback (after a resize rebuild)" "$resized"
expect_eq "$(grep -cxF "$CLAUSES146" <<<"$resized")" "1" "the resize rebuild did not paint the group as its one line"
expect_lacks "$resized" -F "Read(about.py)" "the resize rebuild unfolded the group"

# /settings → Verbose output → on: a cell per call again, at once.
type_text "$S146" "/settings"
sleep 0.3
keys "$S146" Enter
wait_for 3 "$S146" -F "Search by name or description" || fail "/settings did not open"
type_text "$S146" "verbose"
menu="$(wait_pane 3 "$S146" -E "→ Verbose output +◯ off")" ||
	fail "the Verbose output row does not read off in a session that never set it"
dump "/settings filtered to the Verbose output row" "$menu"
keys "$S146" Enter
wait_for 3 "$S146" -F "Verbose output: on" || fail "no 'Verbose output: on' toast after Enter"
keys "$S146" Escape
sleep 0.3
keys "$S146" Escape
sleep 1.0
verbose="$(pane "$S146" -S -400)"
dump "captured pane + scrollback (Verbose output on)" "$verbose"
for cell in "Bash(ls -la)" "Read(about.py)" "Bash(grep -rn 'card()' .)" "Bash(head -n 20 README.md)" "Bash(python3 about.py)"; do
	expect_has "$verbose" -F "$cell" "Verbose output did not give $cell its own cell back"
done
expect_lacks "$verbose" -F "$CLAUSES146" "Verbose output left the collapsed line on screen"
expect_eq "$(grep -cE "^Thought for [0-9]+s" <<<"$verbose")" "2" \
	"Verbose output lost a thought"
# …each back in its place: the first between the listing and the search.
first_thought="$(grep -nE "^Thought for [0-9]+s" <<<"$verbose" | head -1 | cut -d: -f1)"
search_cell="$(grep -nF "Bash(grep -rn 'card()' .)" <<<"$verbose" | tail -1 | cut -d: -f1)"
if [ -z "$first_thought" ] || [ -z "$search_cell" ] || [ "$first_thought" -ge "$search_cell" ]; then
	fail "Verbose output did not put the thought between the rounds back above the search (rows ${first_thought:-none}, ${search_cell:-none})"
fi
wait_file 5 "$SMOKE_CFG/settings.json" -E '"verbose": *true' ||
	fail "the Verbose output row did not persist to settings.json: $(cat "$SMOKE_CFG/settings.json" 2>/dev/null)"

keys "$S146" C-c
wait_gone 10 "$S146" || fail "the app did not quit on Ctrl+C"

# Verbose output turned OFF while a turn runs (docs/tools/tool-groups.md *Verbose
# output*): the listing already committed as a cell, and the rebuild the row
# triggers has to hold it as the open group for the reads after it to join.
S146b="${S}_toolgroups_midturn"
launch "$S146b" 100 44 "env ${CFG_ENV_NOHIST} ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN"
submit "$S146b" "explore the project for me"
wait_for 15 "$S146b" -F "Thinking…" ||
	fail "the second run never reached its thought between the rounds"
expect_has "$(pane "$S146b")" -F "Bash(ls -la)" "Verbose output on did not give the listing its own cell"
type_text "$S146b" "/settings"
sleep 0.3
keys "$S146b" Enter
wait_for 3 "$S146b" -F "Search by name or description" || fail "/settings did not open mid-turn"
type_text "$S146b" "verbose"
wait_pane 3 "$S146b" -E "→ Verbose output +✔ on" >/dev/null ||
	fail "the Verbose output row does not read on in a verbose session"
keys "$S146b" Enter
wait_for 3 "$S146b" -F "Verbose output: off" || fail "no 'Verbose output: off' toast after Enter"
# The first Esc clears the query, the second closes the menu; neither reaches
# the running turn.
keys "$S146b" Escape
sleep 0.3
keys "$S146b" Escape
wait_summaries 25 "$S146b" 1 >/dev/null || fail "the explore demo never finished after the switch"
midturn="$(pane "$S146b" -S -400)"
dump "captured pane + scrollback (Verbose output turned off mid-turn)" "$midturn"
expect_lacks "$midturn" -F "Conversation interrupted" "closing /settings interrupted the turn"
expect_eq "$(grep -cF "$GROUP146" <<<"$midturn")" "1" \
	"the run did not end as one line covering the listing from before the switch"
expect_lacks "$midturn" -F "Listed 1 directory (ctrl+o" "the listing from before the switch settled as a line of its own"
expect_lacks "$midturn" -F "Bash(ls -la)" "the listing kept the cell it had before the switch"

keys "$S146b" C-c
wait_gone 10 "$S146b" || fail "the app did not quit on Ctrl+C"
