#!/usr/bin/env bash
# Phase 199 — watch unsaved work and interrupt in the original process
# Hold a command open behind a file gate, park its chat, then start a slow
# model reply from the controller. Neither live tail comes from the rollout.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
owner="${S}_source"
viewer="${S}_mirror"
work="$(work_dir)"
cmd="env $CFG_ENV_NOHIST ALTER_ZERO_CHUNK_DELAY_MS=90 $BIN_ABS"
touch "$SMOKE_HOME/hold"
smoke_on_exit 'rm -f "$SMOKE_HOME/hold"'
cat >"$SMOKE_HOME/long-command" <<'SH'
mkdir ../started || exit 1
while [ -f ../hold ]; do sleep 0.1; done
SH
launch -c "$work" "$owner" 110 33 "$cmd"
submit "$owner" '!sh ../long-command'
poll 8 test -d "$SMOKE_HOME/started" || fail 'command never started'
file="$(find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | head -1)"
keys "$owner" Left n
wait_for 5 "$owner" -E "$FOOTER_RE" || fail 'host did not park the first chat'
launch -c "$work" "$viewer" 102 36 "$cmd"
keys "$viewer" Left
wait_for 5 "$viewer" -E 'long-command +Working' || fail 'missing working row'
keys "$viewer" Down Enter
wait_for 5 "$viewer" -F 'Running…' || fail 'missing running command'
expect_file_lacks "$file" -F '"type":"tool"' 'the command unexpectedly finished'
if ! shown="$(wait_pane 6 "$viewer" -E '\([1-9][0-9]*s\)')"; then
	dump 'parked command clock' "$shown"
	fail 'the parked command clock did not advance'
fi
keys "$viewer" C-t
wait_for 5 "$viewer" -F 'Controlling' || fail 'could not take control'
keys "$viewer" C-c
wait_file 5 "$file" -F 'Interrupted by user' || fail 'interrupt did not reach parked command'
wait_for 5 "$viewer" -F 'Ready' || fail 'controller lost its chat after interrupt'
submit "$viewer" 'stream some markdown to me'
marker='A markdown tour, streamed slowly'
wait_for 10 "$viewer" -F "$marker" || fail 'no live tokens in the mirror'
expect_file_lacks "$file" -F "$marker" 'reply was already saved before it appeared'
keys "$viewer" C-c
wait_file 8 "$file" -F 'Conversation interrupted' || fail 'interrupt did not reach streaming turn'
wait_file 5 "$file" -F "$marker" || fail 'unsaved partial reply lost on interrupt'
wait_for 5 "$viewer" -F 'Conversation interrupted' || fail 'no saved interrupted turn in mirror'
expect_lacks "$(pane "$owner")" -F "$marker" 'a parked turn took over the host terminal'
keys "$viewer" Left
wait_for 5 "$viewer" -E 'long-command +Ready' || fail 'did not return to the ready row'
