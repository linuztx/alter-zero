#!/usr/bin/env bash
# Phase 181 — /fork continues in a copy of the conversation, recorded apart, the original let go
#
# `/fork` (docs/sessions/fork.md) keeps the conversation on screen and moves
# it to a new id: the original's file is left as it stood, and the copy is
# recorded at once to a file of its own whose meta names the original. Then:
#   1. `/fork` with nothing said, and `/fork` while a turn runs, are refused
#      with toasts, and record nothing;
#   2. after `/fork` the transcript is still on screen, once, and the next
#      turn reaches the copy's file only;
#   3. the original is let go: another alter-zero resumes it as its own, with
#      no open-elsewhere notice;
#   4. the copy is held: another alter-zero opening it shows the notice.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S181A="${S}_forkA"
S181B="${S}_forkB"
S181C="${S}_forkC"
F181_FORKED="Forked into a new conversation"
F181_EMPTY="Nothing to fork"
F181_BUSY="/fork is disabled while a task is in progress"
F181_HELD="This conversation is open in another app"

# The rollout files recorded so far.
f181_rollouts() { find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | sort; }
# Exactly $1 rollout files exist.
f181_rollouts_are() { [ "$(f181_rollouts | wc -l | tr -d ' ')" = "$1" ]; }
# A rollout's id, as `--resume` takes it: the file name after `rollout-{stamp}-`.
f181_id() { local name; name="$(basename "$1" .jsonl)"; printf '%s' "${name:28}"; }

# A 1.5 s pause before each reply streams: the window the mid-turn /fork
# lands in.
launch "$S181A" 80 24 "env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=1500 $BIN"

# 1. Nothing said yet: nothing to fork.
submit "$S181A" "/fork"
f181_empty="$(wait_pane 5 "$S181A" -F "$F181_EMPTY")"
note "A's /fork before anything was said"
printf '%s\n' "$f181_empty"

# …and mid-turn: the copy would be cut in the middle of a reply.
submit "$S181A" "$USER_MSG"
wait_for 5 "$S181A" -F "❯ $USER_MSG" || fail "A's first turn never started"
submit "$S181A" "/fork"
f181_busy="$(wait_pane 5 "$S181A" -F "$F181_BUSY")"
note "A's /fork while its first turn runs"
printf '%s\n' "$f181_busy"
wait_summaries 20.1 "$S181A" 1 -S -40 >/dev/null || fail "A's first turn never settled"
poll 5 f181_rollouts_are 1 || fail "A's first turn never recorded its conversation"
f181_files_before="$(f181_rollouts | wc -l | tr -d ' ')"
f181_original="$(f181_rollouts | head -1)"
f181_original_id="$(f181_id "$f181_original")"
f181_as_it_stood="$(cksum <"$f181_original")"

# 2. /fork: the transcript stays, the copy gets a file of its own.
submit "$S181A" "/fork"
f181_forked="$(wait_pane 5 "$S181A" -S -60 -- -F "$F181_FORKED")"
note "A's /fork (the copy)"
printf '%s\n' "$f181_forked"
poll 5 f181_rollouts_are 2 || fail "/fork never recorded the copy to a file of its own"
f181_copy="$(f181_rollouts | grep -vxF "$f181_original" | head -1)"
f181_copy_id="$(f181_id "${f181_copy:-/nonexistent}")"
f181_original_after_fork="$(cksum <"$f181_original")"
submit "$S181A" "after the fork"
wait_summaries 20.1 "$S181A" 2 -S -80 >/dev/null || fail "A's turn after the fork never settled"
wait_file 5 "${f181_copy:-/nonexistent}" -F "after the fork" ||
	fail "the turn after /fork never reached the copy's file"

# 3. The original is let go: B resumes it as its own.
launch "$S181B" 80 24 "$APP --resume $f181_original_id"
f181_resumed="$(wait_pane 10 "$S181B" -S -40 -- -F "❯ $USER_MSG")"
note "B's --resume of the original A forked"
printf '%s\n' "$f181_resumed"
keys "$S181B" C-c
wait_gone 5 "$S181B" || fail "instance B never quit"

# 4. The copy is A's: C opening it is shown the notice.
launch -w "$F181_HELD" "$S181C" 80 24 "$APP --resume $f181_copy_id"
f181_held="$(pane "$S181C" -S -40)"
note "C's --resume of the copy A holds"
printf '%s\n' "$f181_held"

expect_has "$f181_empty" -F "$F181_EMPTY" "/fork with nothing said did not say so"
expect_has "$f181_busy" -F "$F181_BUSY" "/fork mid-turn was not refused with its toast"
expect_eq "$f181_files_before" "1" "a refused /fork recorded a file"
expect_has "$f181_forked" -F "$F181_FORKED" "/fork showed no confirmation"
expect_eq "$(count_msg_lines "$f181_forked" "$USER_MSG")" "1" "the transcript is not on screen exactly once after /fork"
expect_has "$f181_forked" -F "$EXPECT_REPLY" "the reply left the screen with /fork"
expect_ne "$f181_copy_id" "$f181_original_id" "the copy kept the original's id"
expect_file_has "${f181_copy:-/nonexistent}" -F "\"forked_from\":\"$f181_original_id\"" "the copy's meta does not name the original"
expect_file_has "${f181_copy:-/nonexistent}" -F "$USER_MSG" "the copy's file lacks the conversation it copied"
expect_file_lacks "$f181_original" -F '"forked_from"' "the original's meta names a conversation it was forked from"
expect_eq "$f181_original_after_fork" "$f181_as_it_stood" "/fork changed the original's file"
expect_file_lacks "$f181_original" -F "after the fork" "the turn after /fork reached the original's file"
expect_lacks "$f181_resumed" -F "$F181_HELD" "the original was still held after /fork"
expect_has "$f181_resumed" -F "$EXPECT_REPLY" "resuming the original did not bring its reply back"
expect_has "$f181_held" -F "$F181_HELD" "the copy was not held by the alter-zero that forked it"
