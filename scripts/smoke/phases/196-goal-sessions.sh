#!/usr/bin/env bash
# Phase 196 — a startup prompt pauses saved goal work and a read-only fork owns its changes
#
# Keep the source open while the second process forks it. See
# docs/slash-commands/goal.md and docs/sessions/session-lock.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

original="${S}_original"
other="${S}_other"
work="$(work_dir)"
app="env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=10 ALTER_ZERO_CHUNK_DELAY_MS=1 $BIN_ABS"
launch -c "$work" "$original" 112 32 "$app"
submit "$original" '/goal check the original'
wait_summaries 15 "$original" 1 -S -80 >/dev/null || fail "the goal turn did not finish"
file="$(find "$SMOKE_SESSIONS" -name 'rollout-*.jsonl' | head -1)"
wait_file 5 "${file:-/nonexistent}" -F '"status":"active"' || fail "no saved active goal"
keys "$original" C-c
wait_gone 5 "$original" || fail "the original did not close"

# A CLI prompt takes precedence over the old instructions and skips the
# question. The next model request should explicitly see that work stopped.
launch -c "$work" -w 'a separate question' "$original" 112 32 "$app --continue 'a separate question'"
wait_summaries 15 "$original" 2 -S -100 >/dev/null || fail "the startup prompt did not finish"
resumed="$(pane "$original")"
dump "active goal reopened with a separate prompt" "$resumed"
expect_lacks "$resumed" -F 'Resume paused goal?' "a question blocked the startup prompt"
expect_has "$resumed" -F 'Goal paused (/goal resume)' "an old goal still looks active"
wait_file 5 "$file" -F '"status":"paused"' || fail "the startup pause did not persist"
expect_file_has "$file" -F 'goal is paused' "the old instructions still ask for work"

name="$(basename "$file" .jsonl)"
before="$(cksum <"$file")"
launch -c "$work" -w 'open in another app' "$other" 112 32 "$app --resume ${name:28}"
readonly_pane="$(pane "$other")"
dump "read-only view of the paused goal" "$readonly_pane"
expect_lacks "$readonly_pane" -F 'Resume paused goal?' "a read-only session offered to resume"
keys "$other" f
wait_for 5 "$other" -F 'Forked into a new conversation' || fail "the notice could not fork"
copy="$(find "$SMOKE_SESSIONS" -name 'rollout-*.jsonl' ! -path "$file" | head -1)"
wait_file 5 "${copy:-/nonexistent}" -F '"objective":"check the original"' || fail "the fork lost the goal"
expect_file_has "$copy" -F 'goal is paused' "the fork replays the goal as active"
submit "$other" '/goal clear'
wait_file 5 "$copy" -F '"type":"goal_cleared"' || fail "the fork did not record the clear"
expect_eq "$(cksum <"$file")" "$before" "clearing the fork changed the original"
submit "$original" '/goal'
wait_for 5 "$original" -F 'Objective: check the original' || fail "the original lost its goal"
