#!/usr/bin/env bash
# Phase 209 — a draft that fills the composer's row moves to the next one

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# A draft used to run up to the terminal's edge with the caret wedged in its
# last cell, still on the row though nothing more fitted there. The field ends
# two columns short of it now (docs/input/textarea.md *The edge of the field*):
# one for the caret and one left blank, so the character that doesn't fit
# takes the next row and the caret follows it. Read from the pane, where the
# hardware cursor is the terminal's own: the report's 87 columns hold 83
# characters after the prompt.
S209="${S}_fieldedge"
launch "$S209" 87 24
seat() { tmux display-message -p -t "$S209" '#{cursor_x} #{cursor_y}'; }
seated() { [ "$(seat)" = "$1" ]; }
run_of() { printf "$1%.0s" $(seq 1 "$2"); }

home_row="$(seat | cut -d' ' -f2)"
type_text "$S209" "$(run_of l 83)"
poll 5 seated "85 $home_row" || fail "the caret after a full row rests at ($(seat)), not in the field's own caret column (85 $home_row)"
full="$(pane "$S209")"
dump "83 characters at 87 columns, caret at $(seat)" "$full"
expect_has "$full" -E "^❯ l{83}$" "a full row does not hold 83 characters"

# One more and it wraps, taking the caret along.
type_text "$S209" "."
poll 5 seated "3 $((home_row + 1))" || fail "the caret did not follow the wrapped character: it rests at ($(seat))"
wrapped="$(pane "$S209")"
dump "the 84th character, caret at $(seat)" "$wrapped"
expect_has "$wrapped" -E "^❯ l{83}$" "the full row lost a character to the wrap"
expect_has "$wrapped" -E "^  \.$" "the 84th character is not on the row below"

# Deleting it brings the caret back up.
keys "$S209" BSpace
poll 5 seated "85 $home_row" || fail "the caret did not come back to the full row: it rests at ($(seat))"
keys "$S209" C-u
poll 5 seated "2 $home_row" || fail "Ctrl+U did not empty the draft: the caret rests at ($(seat))"

# The report itself: the same text in one paste.
tmux set-buffer -b fieldedge "$(run_of l 83)."
tmux paste-buffer -p -b fieldedge -t "$S209"
poll 5 seated "3 $((home_row + 1))" || fail "after a paste the caret rests at ($(seat)), not after its last character"
dump "the same text pasted, caret at $(seat)" "$(pane "$S209")"
expect_has "$(pane "$S209")" -E "^  \.$" "a pasted draft does not wrap where a typed one does"
