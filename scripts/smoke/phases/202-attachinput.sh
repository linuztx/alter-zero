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
launch -c "$work" "$host" 110 34 "$cmd"
submit "$host" 'orchard sample'
wait_summaries 12 "$host" 1 -S -120 >/dev/null || { fail 'no first turn'; exit 1; }
file="$(find "$SMOKE_SESSIONS" -name 'rollout-*.jsonl' -type f | head -1)"
launch -c "$work" "$visitor" 110 34 "$cmd"
keys "$visitor" Left
wait_for 6 "$visitor" -E 'orchard sample +Ready' || { fail 'no live chat'; exit 1; }
keys "$visitor" Down Enter
type_text "$host" 'Review the patch'
wait_for 6 "$visitor" -xF '❯ Review the patch' || { fail 'no draft'; exit 1; }
keys "$visitor" C-d
wait_for 5 "$visitor" -F 'C O N T E X T' || fail 'no context'
keys "$visitor" C-g
wait_for 5 "$visitor" -F 'Agent command center' || fail 'Ctrl+G did not detach over Ctrl+D'
expect_has "$(pane "$host")" -xF '❯ Review the patch' 'detaching changed the draft'
keys "$visitor" Enter
wait_for 5 "$visitor" -xF '❯ Review the patch' || { fail 'could not rejoin'; exit 1; }
head -c 1048577 /dev/zero | tr '\0' x | tmux load-buffer -
tmux paste-buffer -p -t "$visitor"
keys "$visitor" Enter
wait_for 8 "$visitor" -F '1 MiB' || fail 'no local paste limit'
expect_lacks "$(pane "$host")" -F '1 MiB' 'local paste limit reached the writer'
expect_file_lacks "$file" -F 'Review the patch' 'a rejected paste submitted the unfinished draft'
tmux set-buffer -- ' again'
tmux paste-buffer -p -t "$visitor"
wait_for 5 "$host" -xF '❯ Review the patch again' || fail 'could not retry with a smaller paste'
keys "$visitor" C-g
wait_for 5 "$visitor" -F 'Agent command center' || fail 'Ctrl+G did not detach from a non-empty composer'
