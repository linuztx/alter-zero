#!/usr/bin/env bash
# Phase 199 — the terminal title follows the project and conversation, then restores the shell's title

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The terminal's title (docs/screen/terminal-title.md). Watch both ends of
# the update: tmux's pane title and the raw bytes the app writes before
# tmux reads them. The working directory gives the project a known name.
S199="${S}_termtitle"
TT_GO="$SMOKE_TMP/termtitle.go"
TT_RAW="$SMOKE_TMP/termtitle.raw"
TT_DIR="$(work_dir titled-project)"

tt_launch() {
	local sess="$1"
	shift
	rm -f "$TT_GO"
	: >"$TT_RAW"
	launch -n -c "$TT_DIR" "$sess" 100 30 "until [ -e $TT_GO ]; do sleep 0.05; done; exec env $CFG_ENV_NOHIST $* $BIN_ABS"
	tmux pipe-pane -t "$sess" -o "cat >> $TT_RAW"
	touch "$TT_GO"
	wait_for 10 "$sess" -E '^❯' || fail "the app never came up in $sess"
}
tt_pane_is() { [ "$(tmux display-message -p -t "$1" '#{pane_title}')" = "$2" ]; }
tt_titles() {
	python3 - "$TT_RAW" <<'PY'
import re, sys
for title in re.findall(rb"\x1b\]0;([^\x07\x1b]*)\x07", open(sys.argv[1], "rb").read()):
    print(title.decode() or "<empty>")
PY
}

# Save the old title before the first OSC 0. A thread title replaces the
# project alone once the demo names the conversation.
tt_launch "$S199" ALTER_ZERO_TERMINAL_TITLE=1 ALTER_ZERO_THREAD_TITLE=1 ALTER_ZERO_STARTUP_DELAY_MS=1200
poll 5 tt_pane_is "$S199" "titled-project" || fail "tmux did not show the project at launch"
wait_file 5 "$TT_RAW" -aF $'\e[22;0t\e]0;titled-project\a' || fail "the project title did not follow the save"
submit "$S199" "who is the current world chess champ"
poll 10 tt_pane_is "$S199" "Current world chess champ | titled-project" || fail "tmux did not show the thread and project"
wait_summaries 30 "$S199" 1 -S -300 >/dev/null || fail "the turn never finished"
# Cycling the row changes the live title even with the menu still open.
submit "$S199" "/settings"
wait_for 5 "$S199" -F "Enter/Space to change" || fail "no settings menu"
tmux send-keys -t "$S199" -l "title"
wait_for 5 "$S199" -E "→ Thread title +true" || fail "no thread title setting"
tmux send-keys -t "$S199" Down
wait_for 5 "$S199" -E "→ Terminal title +thread \+ project" || fail "no terminal title setting"
tmux send-keys -t "$S199" Enter
poll 5 tt_pane_is "$S199" "Current world chess champ" || fail "thread only did not hide the project"
tmux send-keys -t "$S199" Enter
wait_file 5 "$TT_RAW" -aF $'\e]0;\a\e[23;0t' || fail "turning the title off did not hand it back"
tmux send-keys -t "$S199" Enter
poll 5 tt_pane_is "$S199" "Current world chess champ | titled-project" || fail "the project never came back"
wait_file 5 "$TT_RAW" -aF $'\e[22;0t\e]0;Current world chess champ | titled-project\a' || fail "turning the title on did not save again"
tmux send-keys -t "$S199" Escape
wait_for 5 "$S199" -F "Hide thinking" || fail "Esc did not clear the settings search"
tmux send-keys -t "$S199" Escape
wait_for 5 "$S199" -F "Terminal title: thread + project" || fail "Esc did not close the settings menu"
submit "$S199" "/quit"
wait_gone 5 "$S199" || fail "the app did not exit on /quit"
wait_file 5 "$TT_RAW" -aF $'\e]0;\a\e[23;0t' || fail "the quit did not clear and restore the terminal title"
expect_eq "$(tt_titles)" $'titled-project\nCurrent world chess champ | titled-project\nCurrent world chess champ\n<empty>\nCurrent world chess champ | titled-project\n<empty>' \
	"one title per change and an empty one at quit"

# With terminal titles off, even the terminal's title stack stays put.
tt_launch "${S199}_off" ALTER_ZERO_TERMINAL_TITLE=0
submit "${S199}_off" "/quit"
wait_gone 5 "${S199}_off" || fail "the app did not exit on /quit with titles off"
grep -qF '❯' "$TT_RAW" || fail "the capture recorded no frame, so its silence proves nothing"
expect_eq "$(tt_titles)" "" "a terminal title was written with titles off"
expect_file_lacks "$TT_RAW" -aF $'\e[22;0t' "titles off still saved the terminal title"
expect_file_lacks "$TT_RAW" -aF $'\e[23;0t' "titles off still restored the terminal title"
