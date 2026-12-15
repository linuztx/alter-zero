#!/usr/bin/env bash
# Phase 193d — editing, paging and asking across different live window sizes
# See docs/sessions/command-center.md and docs/input/textarea.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
smoke_live_sessions
owner="${S}_tall"
viewer="${S}_short"
live="$LIVE_ENV ALTER_ZERO_STARTUP_DELAY_MS=300 $BIN_ABS"
project="$(work_dir review)"
git -C "$project" init -q
for i in {1..24}; do printf 'PATCH-ROW-%02d\n' "$i"; done > "$project/example.txt"
launch -c "$project" "$owner" 110 56 "$live"
launch "$viewer" 80 26 "$live"
keys "$viewer" F6
require_text "$viewer" "All 2"
keys "$viewer" Down Enter
require_text "$viewer" "F6 agents"
tmux resize-window -t "$viewer" -x 44 -y 16
# 62 letters. On the viewer there are 41 columns per line, so the last
# caret is at column 21 of the second line. The owner has one visual line.
type_text "$owner" abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789
require_text "$viewer" "0123456789"
keys "$viewer" Up X
require_text "$owner" "abcdefghijklmnopqrstuXvwxyz"
keys "$owner" Up Y
require_text "$viewer" "❯ Yabcde"
keys "$viewer" C-c
require_text "$owner" "← for agents"
# A short viewer scrolls even when every row fits on the owner's screen.
submit "$viewer" '!for i in $(seq 1 20); do echo LINE-$i; done'
require_text "$owner" "LINE-20"
keys "$viewer" C-o
require_text "$viewer" "LINE-20"
expect_lacks "$(pane "$viewer")" -F "LINE-3" "transcript did not initially follow the end"
keys "$viewer" Home
require_text "$viewer" "LINE-3"
expect_lacks "$(pane "$viewer")" -F "LINE-20" "Home did not reach the start of the transcript"
keys "$owner" End
require_text "$viewer" "LINE-20"
keys "$owner" C-o
require_text "$owner" "← for agents"
# Git is read from the shared project's directory. A tall owner must
# leave a short viewer enough room to scroll all the way to the end.
tmux resize-window -t "$viewer" -x 105 -y 22
submit "$viewer" "/diff"
require_text "$viewer" "PATCH-ROW-01"
expect_lacks "$(pane "$viewer")" -F "PATCH-ROW-24" "the patch should be longer than the viewport"
keys "$viewer" Enter End
require_text "$viewer" "PATCH-ROW-24"
require_text "$owner" "Patch focus"
keys "$owner" Home
require_text "$viewer" "PATCH-ROW-01"
keys "$viewer" q
require_text "$owner" "← for agents"
tmux resize-window -t "$viewer" -x 105 -y 42
# Both pages of the context overlay are shared. Covering one with the
# local command center must not hide it on the other terminal.
keys "$owner" C-d
require_text "$viewer" "C O N T E X T"
keys "$viewer" Tab
require_text "$owner" "C L A S S I F I E R"
require_text "$viewer" "C L A S S I F I E R"
keys "$viewer" F6
require_text "$viewer" "Agent command center"
require_text "$owner" "C L A S S I F I E R"
keys "$owner" Tab
require_text "$owner" "C O N T E X T"
keys "$viewer" Escape
require_text "$viewer" "C O N T E X T"
keys "$viewer" q
require_text "$owner" "← for agents"
# Enter and Tab are possible command-center keys and real shared form keys.
submit "$viewer" "ask me some questions"
require_text "$viewer" "What's your favorite way to drink coffee?"
keys "$viewer" 2
require_text "$owner" "[ ] Preview panel"
keys "$owner" 1
require_text "$viewer" "[✔] Preview panel"
keys "$viewer" Down Down Down Down Enter
require_text "$owner" "Notes: press n to add notes"
keys "$owner" n
require_text "$viewer" "Enter/Esc to save and go back"
type_text "$viewer" "same note"
require_text "$owner" "same note"
keys "$viewer" Escape
# The typed and saved note have identical labels. Wait for the selection
# hint before a different keyboard answers, or its 1 goes into the field.
require_text "$owner" "n to add notes"
require_text "$owner" "Notes: same note"
keys "$owner" 1
require_text "$viewer" "Review your answers"
require_text "$viewer" "→ Latte"
keys "$viewer" Enter
require_text "$owner" "User answered Alter Zero's questions:"
require_text "$viewer" "User answered Alter Zero's questions:"
dump "one set of submitted answers from two keyboards" "$(pane "$viewer")"

# An attached alternate screen has no terminal scrollback. Its user must
# still be able to read every line of a pending write before approving.
tmux resize-window -t "$viewer" -x 80 -y 22
submit "$viewer" "staggered permission demo"
require_text "$viewer" "Do you want to create big_module.py?"
expect_lacks "$(pane "$viewer")" -F "VALUE_01" "the approval should overflow the viewer"
keys "$viewer" PageUp PageUp PageUp PageUp
require_text "$viewer" "VALUE_01"
expect_has "$(pane "$viewer")" -F "pgup/pgdn" "the live header has no paging hint"
expect_has "$(pane "$owner")" -F "Do you want to create big_module.py?" "the viewer moved the owner"
keys "$viewer" PageDown PageDown PageDown PageDown
require_text "$viewer" "Do you want to create big_module.py?"
keys "$viewer" 1
require_text "$owner" "Do you want to create tiny_note.py?"
require_text "$viewer" "Do you want to create tiny_note.py?"
expect_lacks "$(pane "$viewer")" -F "pgup/pgdn" "a short prompt kept the paging hint"
keys "$owner" 1
require_text "$viewer" "Both files are written"
