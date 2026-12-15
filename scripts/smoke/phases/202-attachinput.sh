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
head -c 1048577 /dev/zero | tr '\0' x | tmux load-buffer -
tmux paste-buffer -p -t "$visitor"
keys "$visitor" Enter
check_frame "$visitor" 'local paste limit' -F '1 MiB'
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
# The second Enter follows a viewer cursor move, not a replacement edit.
# Wait for the following paste to land before checking the recording.
keys "$visitor" End Enter
tmux set-buffer -- ' again'
tmux paste-buffer -p -t "$visitor"
check_frame "$host" 'smaller paste appended to the unfinished draft' -xF '❯ Review the patch again'
expect_file_lacks "$file" -F 'Review the patch' 'a rejected paste submitted the unfinished draft'
keys "$visitor" C-g
check_frame "$visitor" 'Ctrl+G detached from a non-empty composer' -F 'Agent command center'
