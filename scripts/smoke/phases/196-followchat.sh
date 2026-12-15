#!/usr/bin/env bash
# Phase 196 — follow another terminal from /agents and return to the same row
#
# Two processes, one writer (docs/agents/agent-center.md). The visitor
# has no parked chats: ← used to do nothing here, and Esc opened /resume.
# Use real appends, a rewrite and a lock handoff in a throwaway checkout.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

owner="${S}_owner"
reader="${S}_reader"
work="$(work_dir)"
cmd="env $CFG_ENV_NOHIST ALTER_ZERO_CHECKPOINTS=1 ALTER_ZERO_CHECKPOINTS_DIR=$SMOKE_TMP/checkpoints ALTER_ZERO_CHUNK_DELAY_MS=2 $BIN_ABS"
name='cedar table'
follow='Read-only · Following saved updates'
back='←/esc agents'

printf 'original\n' >"$work/project.txt"
launch -c "$work" "$owner" 120 32 "$cmd"
submit "$owner" "$name"
wait_summaries 20 "$owner" 1 -S -80 >/dev/null || fail 'the original chat never settled'
file="$(find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | head -1)"
wait_file 5 "$file" -E '"type":"checkpoint".*"after":[1-9]' || fail 'the owner did not record a checkpoint'
# Simulate an older host with no native attachment. Withdraw only this
# fixture's endpoint, not its writer lock, the shared directory or any
# other rollout. Do the same for the second legacy writer.
withdraw_endpoint() {
python3 -I - "$SMOKE_SESSIONS" "$file" <<'FIXTURE' || exit 1
import hashlib, os, pathlib, stat, sys
sessions, rollout = (pathlib.Path(arg).resolve(strict=True) for arg in sys.argv[1:])
if sessions not in rollout.parents or not rollout.is_file() or not rollout.match('rollout-*.jsonl'):
    sys.exit('not a smoke rollout')
uid = os.geteuid()
name = hashlib.sha256(os.fsencode(rollout)).hexdigest()[:32]
root = pathlib.Path(f"/tmp/alter-zero-mirror-{uid}")
entry = root / f"v6-{name}.sock"
if entry.exists():
    directory = root.lstat()
    if directory.st_uid != uid or not stat.S_ISDIR(directory.st_mode) or stat.S_IMODE(directory.st_mode) != 0o700:
        sys.exit('not a private socket directory')
    socket = entry.lstat()
    if socket.st_uid != uid or not stat.S_ISSOCK(socket.st_mode):
        sys.exit('not a smoke socket')
    entry.unlink()
FIXTURE
}
withdraw_endpoint
launch -c "$work" "$reader" 120 28 "$cmd"
keys "$reader" Left
wait_for 5 "$reader" -F "$name" || fail 'the running chat was not listed'
keys "$reader" C-g / c e d a r
wait_for 5 "$reader" -F "› ○ $name" || fail 'search never selected the running chat'
keys "$reader" Enter
if ! shown="$(wait_pane 5 "$reader" -F "$follow")"; then
	dump 'opening a session held elsewhere' "$shown"
	fail 'the running session replaced the source chat instead of opening a live follower'
	exit 1
fi
wait_for 5 "$reader" -F "$SETTLED_REPLY" || fail 'missing recorded reply'
expect_has "$shown" -F "$back" 'no way back to agents'

# No refresh key: a finished command must arrive while we are looking at it.
# The searched-for output is not part of the command line.
submit "$owner" '!printf "birch-%s\n" one'
one="$(wait_pane 8 "$reader" -F 'birch-one')" || fail 'no live update from the other terminal'
dump 'the first live update' "$one"
expect_has "$one" -F "$follow" 'live update displaced the follower'
keys "$reader" Home
wait_for 5 "$reader" -F "❯ $name" || fail 'Home did not let us read earlier messages'
submit "$owner" '!printf "birch-%s\n" two'
wait_file 5 "$file" -F 'birch-two' || fail 'the second result never reached disk'
keys "$reader" End
two="$(wait_pane 8 "$reader" -F 'birch-two')" || fail 'End did not return to the latest output'
expect_has "$two" -F 'birch-one' 'an append dropped the previous command'
expect_eq "$(printf '%s\n' "$two" | grep -c 'birch-one')" 1 'an append duplicated an old result'

# A retry cannot steal the original. Neither ordinary input nor a paste
# should type into the search under the page or answer anything in the owner.
keys "$reader" r
wait_for 5 "$reader" -F "$follow" || fail 'retry did not respect the writer'
keys "$reader" z z Enter
tmux set-buffer -- 'new query'
tmux paste-buffer -p -t "$reader"
for key in Left Escape; do
	keys "$reader" "$key"
	list="$(wait_pane 5 "$reader" -F "› ○ $name")" || fail "$key did not return to the selected task"
	dump "$key — back at the same search" "$list"
	expect_has "$list" -F 'Agent command center' "$key opened the wrong picker"
	expect_has "$list" -F 'Search: cedar' "$key lost the query"
	expect_has "$list" -F 'Group: Status' "$key lost the grouping"
	expect_lacks "$list" -F 'new query' 'a paste reached the search underneath'
	keys "$reader" Enter
	wait_for 5 "$reader" -F 'birch-two' || fail 'returning did not reopen the follower'
done

# The owner alone sees and answers a permission prompt. Open the row
# again while that turn is still blocked, not just between turns.
question='Do you want to create hello.py?'
submit "$owner" 'rewind-me permission'
wait_for 12 "$owner" -F "$question" || fail 'the owner never reached the approval'
wait_for 8 "$reader" -F 'rewind-me permission' || fail 'the new prompt did not reach the follower'
keys "$reader" Left
wait_for 5 "$reader" -F "› ○ $name" || fail 'Left got stuck during a running turn'
keys "$reader" Enter
running="$(wait_pane 5 "$reader" -F 'rewind-me permission')" || fail 'the running turn did not reopen'
expect_lacks "$running" -F "$question" 'the approval leaked to the follower'
keys "$reader" 1 Enter Escape
wait_for 5 "$reader" -F "› ○ $name" || fail 'Esc did not return during a running turn'
keys "$reader" Enter
wait_for 5 "$reader" -F 'rewind-me permission' || fail 'the approval displaced the preview'
expect_has "$(pane "$owner")" -F "$question" 'the reader answered the approval'
keys "$owner" 3
wait_for 10 "$reader" -F 'left the file alone' || fail 'the completed turn never reached the reader'
wait_summaries 15 "$owner" 2 -S -150 >/dev/null || fail 'the declined turn never settled'

# Rewinding replaces the rollout by rename. The old result must go away,
# and writes to the new file must still be observed at the new width.
keys "$owner" Escape
wait_for 5 "$owner" -F 'esc again' || fail 'the owner could not begin a rewind'
keys "$owner" Escape
wait_for 5 "$owner" -F 'enter to edit message' || fail 'the owner never entered backtrack preview'
keys "$owner" Enter
wait_for 5 "$owner" -E "$FOOTER_RE" || fail 'the owner did not leave backtrack preview'
recalled="$(wait_pane 5 "$owner" -xF '❯ rewind-me permission')" || fail 'the owner could not rewind the second turn'
dump 'owner after rewind' "$recalled"
rewound() {
	local shown
	shown="$(pane "$reader")"
	has "$shown" -F 'birch-two' && lacks "$shown" -F 'rewind-me'
}
poll 8 rewound || fail 'the reader followed the replaced file instead of the current path'
keys "$owner" C-u
tmux resize-window -t "$reader" -x 76 -y 22
wait_for 5 "$reader" -F "$back" || fail 'resize lost the return hint'
submit "$owner" '!printf "birch-%s\n" three'
wait_for 8 "$reader" -F 'birch-three' || fail 'updates stopped after a rewrite or resize'

# The writer can let go without forcing ownership on a reader. A deliberate
# retry adopts the latest history but does not undo intervening file edits.
keys "$owner" C-c
wait_gone 10 "$owner" || fail 'the writer did not exit'
printf 'later edit\n' >"$work/project.txt"
expect_has "$(pane "$reader")" -F "$back" 'the reader took over without a retry'

# An inaccessible lock file isn't proof that a known writer let go.
# Make the path unusable only after the owner has exited.
lock="${file%/*}/.${file##*/}.lock"
mv "$lock" "$lock.saved" && mkdir "$lock" || exit 1
keys "$reader" r
if ! wait_for 5 "$reader" -F 'Cannot verify ownership'; then
	dump 'unavailable lock on retry' "$(pane "$reader")"
	fail 'retry opened a known-held chat without obtaining the lock'
	exit 1
fi
rmdir "$lock" && mv "$lock.saved" "$lock" || exit 1
keys "$reader" r
# Leaving the overlay briefly uncovers the reader's old, resized footer.
# Check history on the settled inline screen, not that transitional frame.
owned="$(wait_settled 10 "$reader" -E "$FOOTER_RE")" || fail 'retry did not open the released chat'
dump 'explicit handoff' "$owned"
expect_has "$owned" -F 'birch-three' 'retry adopted stale history'
expect_file_has "$work/project.txt" -xF 'later edit' 'a retry rewound the checkout'
submit "$reader" '!echo new-writer'
wait_file 5 "$file" -F 'new-writer' || fail 'the new owner did not write to the original file'

# Reuse the vacated pane name. The old writer can now follow, and fork
# without modifying the held conversation or disturbing its new writer.
withdraw_endpoint
launch -c "$work" "$owner" 100 28 "$cmd"
keys "$owner" Left
wait_for 5 "$owner" -F "$name" || fail 'the original vanished after handoff'
keys "$owner" Down Enter
wait_for 5 "$owner" -F 'new-writer' || fail 'the original terminal could not follow back'
keys "$owner" f
wait_for 10 "$owner" -F 'Forked into a new conversation' || fail 'the follower did not fork'
submit "$owner" '!echo private-copy'
source_id="$(basename "$file" .jsonl)"
fork_path() { grep -lF "\"forked_from\":\"${source_id:28}\"" "$SMOKE_SESSIONS"/*/*/*/rollout-*.jsonl; }
poll 5 fork_path >/dev/null || fail 'no new recording named the original'
copy="$(fork_path)"
wait_file 5 "$copy" -F 'private-copy' || fail 'the fork did not accept its own command'
expect_file_has "$copy" -F 'new-writer' 'the fork copied stale history'
expect_file_lacks "$file" -F 'private-copy' 'the fork wrote into the original'
submit "$reader" '!echo still-writing'
wait_file 5 "$file" -F 'still-writing' || fail 'the fork disrupted the owner'
