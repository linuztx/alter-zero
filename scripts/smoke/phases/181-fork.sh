#!/usr/bin/env bash
# Phase 181 — /fork continues in a copy of the conversation, the original kept to resume
#
# `/fork` (docs/sessions/fork.md) carries the conversation on screen on in a
# file of its own under a new id, and leaves the one it was recorded to as it
# stood at the fork, for /resume. In order:
#   1. with nothing said yet, /fork is refused with a toast and records
#      nothing;
#   2. after a turn, /fork confirms with a toast, the transcript stays on
#      screen, and the fork's file is written at once, beside the original,
#      with the same conversation and a meta that names the original by id;
#   3. the next turn lands in the fork's file only;
#   4. /resume lists the original (the fork is the file being written, so it
#      is left out) and brings it back without the fork's turn.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S181="${S}_fork"
F181_FORKED="Forked into a new conversation"
F181_EMPTY="Nothing to fork"
F181_TURN="a fork of its own"

# The rollout files recorded so far.
f181_rollouts() { find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | sort; }
# Exactly $1 rollout files exist.
f181_rollouts_are() { [ "$(f181_rollouts | wc -l | tr -d ' ')" = "$1" ]; }

launch "$S181" 80 24

# 1. Nothing said yet: nothing to fork.
type_text "$S181" "/fork"
wait_for 5 "$S181" -F "Continue in a copy of the current chat" ||
	fail "the palette never listed /fork"
keys "$S181" Enter
f181_empty="$(wait_pane 5 "$S181" -F "$F181_EMPTY")" || fail "/fork with nothing said was not refused"
note "/fork with nothing said"
printf '%s\n' "$f181_empty"
f181_files_empty="$(f181_rollouts | wc -l | tr -d ' ')"

# 2. A turn, then the fork.
submit "$S181" "$USER_MSG"
wait_summaries 20.1 "$S181" 1 -S -40 >/dev/null
f181_original="$(f181_rollouts | head -1)"
type_text "$S181" "/fork"
wait_for 5 "$S181" -F "Continue in a copy of the current chat" ||
	fail "the palette never listed /fork after a turn"
keys "$S181" Enter
f181_forked="$(wait_pane 5 "$S181" -S -60 -- -F "$F181_FORKED")" || fail "/fork never confirmed the fork"
note "/fork after a turn"
printf '%s\n' "$f181_forked"
poll 5 f181_rollouts_are 2 || fail "the fork's file was not written at the fork"
f181_fork="$(f181_rollouts | grep -vxF "${f181_original:-/nonexistent}" | head -1)"

# 3. The next turn is the fork's.
submit "$S181" "$F181_TURN"
wait_summaries 20.1 "$S181" 2 -S -80 >/dev/null
wait_file 5 "${f181_fork:-/nonexistent}" -F "$F181_TURN" ||
	fail "the turn after the fork never reached the fork's file"

# 4. /resume brings the original back.
type_text "$S181" "/resume"
wait_for 5 "$S181" -F "Resume a saved chat" || fail "the palette never listed /resume"
keys "$S181" Enter
f181_picker="$(wait_pane 5 "$S181" -F "Resume a previous session")" || fail "/resume did not open the picker"
note "/resume after the fork (the fork is the file being written)"
printf '%s\n' "$f181_picker"
keys "$S181" Enter
f181_back="$(wait_pane 5 "$S181" -S -60 -- -F "❯ $USER_MSG")" || fail "the original never came back"
note "the original, resumed"
printf '%s\n' "$f181_back"
tmux kill-session -t "$S181" 2>/dev/null

# Phase 181: /fork.
expect_eq "$f181_files_empty" "0" "a refused /fork recorded a file"
expect_has "$f181_forked" -F "❯ $USER_MSG" "the transcript left the screen at the fork"
expect_has "$f181_forked" -F "$EXPECT_REPLY" "the reply left the screen at the fork"
expect_ne "${f181_fork:-}" "" "no file of the fork's own"
expect_file_has "${f181_fork:-/nonexistent}" -F "\"text\":\"$USER_MSG\"" "the fork's file lacks the conversation it forked"
expect_file_has "${f181_fork:-/nonexistent}" -F "$EXPECT_REPLY" "the fork's file lacks the reply it forked"
expect_file_has "${f181_original:-/nonexistent}" -F "\"text\":\"$USER_MSG\"" "the original lost its conversation"
f181_name="$(basename "${f181_original:-/nonexistent}" .jsonl)"
expect_file_has "${f181_fork:-/nonexistent}" -F "\"forked_from\":\"${f181_name:28}\"" "the fork's meta does not name the conversation it forked"
expect_file_lacks "${f181_original:-/nonexistent}" -F '"forked_from"' "the original's meta names a conversation it was forked from"
expect_file_lacks "${f181_original:-/nonexistent}" -F "$F181_TURN" "the fork's turn reached the original's file"
expect_eq "$(printf '%s\n' "$f181_picker" | grep -cF "$USER_MSG")" "1" "/resume should list the original once, and not the fork it is writing"
expect_lacks "$f181_back" -F "$F181_TURN" "the resumed original shows the fork's turn"
expect_has "$f181_back" -F "$EXPECT_REPLY" "the resumed original lacks its reply"
