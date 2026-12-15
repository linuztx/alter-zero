#!/usr/bin/env bash
# Phase 202 — rejected input stays local and a visitor can always detach
# Exercise a real draft, not just an empty chat. An oversized paste must
# not submit the old text, close the chat or notify the other keyboard.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
host="${S}_writer"
visitor="${S}_visitor"
work="$(work_dir)"
cmd="env $CFG_ENV_NOHIST ALTER_ZERO_CHUNK_DELAY_MS=2 $BIN_ABS"

# Save the very frame that satisfied each wait (or its last sample), and
# both sides on an early exit, before the fixture kills its tmux server.
frames() {
	dump "writer — $1" "$(pane "$host")"
	dump "visitor — $1" "$(pane "$visitor")"
}
smoke_on_exit 'frames final'
check_frame() {
	local session="$1" label="$2" capture
	shift 2
	capture="$(wait_pane 8 "$session" "$@")" || fail "$label"
	dump "$session — $label" "$capture"
	[ "$SMOKE_FAILS" -eq 0 ] || exit 1
}
launch -c "$work" "$host" 110 34 "$cmd"
submit "$host" 'orchard sample'
first="$(wait_summaries 12 "$host" 1 -S -120)" || { fail 'no first turn'; exit 1; }
dump 'first turn' "$first"
file="$(find "$SMOKE_SESSIONS" -name 'rollout-*.jsonl' -type f | head -1)"
launch -c "$work" "$visitor" 110 34 "$cmd"
keys "$visitor" Left
check_frame "$visitor" 'live chat listed' -E 'orchard sample +Ready'
keys "$visitor" Down Enter
type_text "$host" 'Review the patch'
check_frame "$visitor" 'draft shared' -xF '❯ Review the patch'
keys "$visitor" C-d
check_frame "$visitor" 'context opened' -F 'C O N T E X T'
keys "$visitor" C-g
check_frame "$visitor" 'Ctrl+G detached over Ctrl+D' -F 'Agent command center'
check_frame "$host" 'detaching kept the draft' -xF '❯ Review the patch'
keys "$visitor" Enter
check_frame "$visitor" 'rejoined with the same draft' -xF '❯ Review the patch'
refuse_paste() {
	head -c 1048577 /dev/zero | tr '\0' x | tmux load-buffer -
	tmux paste-buffer -p -t "$visitor"
	keys "$visitor" Enter
	check_frame "$visitor" 'local paste limit' -F '1 MiB'
}
refuse_paste
# Observe both screens through a writer redraw while the notice is active.
# Home in the original terminal moves the cursor without editing.
keys "$host" Home
at_start() { [ "$(tmux display-message -p -t "$1" '#{cursor_x}')" = 2 ]; }
poll 5 at_start "$host" && poll 5 at_start "$visitor" || fail 'Home did not repaint both screens'
writer="$(pane "$host")"
reader="$(pane "$visitor")"
dump 'writer after Home' "$writer"
dump 'visitor after Home' "$reader"
expect_has "$reader" -F '1 MiB' 'paste limit expired before redraw'
expect_lacks "$writer" -F '1 MiB' 'local paste limit reached the writer'
# Opening a search, even editing its query and previewing a match, does
# not edit the draft that Esc or Ctrl+C restores. The next Enter and Tab
# must still be held back until the replacement paste reaches that draft.
keys "$visitor" End Enter C-r
check_frame "$visitor" 'history search opened' -F 'reverse-i-search:'
keys "$visitor" Escape
check_frame "$visitor" 'escaped history search' -E "$FOOTER_RE"
keys "$visitor" Enter C-r
check_frame "$visitor" 'history search reopened' -F 'reverse-i-search:'
type_text "$visitor" orchard
check_frame "$visitor" 'history match previewed' -F 'reverse-i-search: orchard'
keys "$visitor" C-c
check_frame "$visitor" 'cancel restored the unfinished draft' -xF '❯ Review the patch'
# The draft guard must not consume the context pager's own Tab.
keys "$visitor" C-d
check_frame "$visitor" 'context over guarded draft' -F 'C O N T E X T'
keys "$visitor" Tab
check_frame "$visitor" 'classifier over guarded draft' -F 'C L A S S I F I E R'
keys "$visitor" q
check_frame "$visitor" 'guarded draft after pager' -xF '❯ Review the patch'
keys "$visitor" Tab Enter
tmux set-buffer -- ' again'
tmux paste-buffer -p -t "$visitor"
check_frame "$host" 'smaller paste appended to the unfinished draft' -xF '❯ Review the patch again'
expect_file_lacks "$file" -F 'Review the patch' 'a rejected paste submitted the unfinished draft'
keys "$visitor" C-g
check_frame "$visitor" 'Ctrl+G detached from a non-empty composer' -F 'Agent command center'

# A picker has its own query. An ignored paste and an empty Backspace
# must not release Enter. A real filter edit followed by Enter must.
keys "$visitor" Enter
check_frame "$visitor" 'rejoined with the edited draft' -xF '❯ Review the patch again'
keys "$host" C-c
check_frame "$visitor" 'empty composer' -xF '❯'
submit "$visitor" /settings
check_frame "$visitor" 'first setting' -E '→ Hide thinking +false'
refuse_paste
tmux set-buffer -- 'ignored'
tmux paste-buffer -p -t "$visitor"
keys "$visitor" BSpace Enter r e t r y Enter
check_frame "$host" 'Enter after editing the picker query' -E 'Error retry +5'
keys "$visitor" Escape
check_frame "$host" 'the earlier Enter was discarded' -E '→ Hide thinking +false'
keys "$visitor" C-c
check_frame "$visitor" 'picker closed' -xF '❯'

# Two consecutive recalls replace one draft with another of equal length.
for word in alpha bravo; do
	type_text "$host" "$word"
	check_frame "$visitor" 'seed history' -xF "❯ $word"
	keys "$host" C-c
	check_frame "$visitor" 'cleared into history' -xF '❯'
done
keys "$visitor" Up
check_frame "$visitor" 'first recall' -xF '❯ bravo'
refuse_paste
keys "$visitor" Up Enter
wait_file 8 "$file" -F '"text":"alpha"' || fail 'Enter stayed blocked after a same-length recall'
expect_file_lacks "$file" -F '"text":"bravo"' 'Enter submitted the pre-refusal draft'
