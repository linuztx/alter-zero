#!/usr/bin/env bash
# Phase 180 — a conversation open in another app opens read-only

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# ONE WRITER PER CONVERSATION (docs/sessions/session-lock.md). A records a
# turn and stays open, so it holds the conversation's lock. (a) B, launched
# with `--continue 'second thoughts'`, finds it held: the transcript repaints,
# the 🔒 notice stands where the composer would, the prompt waits as a hidden
# draft and nothing is sent or written. (b) `r` while A still runs keeps the
# notice under a `Still open in another app` toast. (c) A quits — its lock
# goes with it — and `r` takes the conversation over: the composer comes back
# holding the draft, and submitting it appends to the SAME file. (d) C,
# launched with `--continue` while B holds it, forks with `f`: its turn
# records a second rollout under an id of its own, carrying the copy, and B's
# file never sees it. (e) A headless `--resume` of the held conversation
# refuses — exit 1, the notice's words on stderr — and writes nothing.
SA="${S}_lock_a"
SB="${S}_lock_b"
SC="${S}_lock_c"
NOTICE="This conversation is open in another app"

# sl_rollouts — every rollout recorded so far, one path per line.
sl_rollouts() { find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | sort; }
sl_count() { sl_rollouts | wc -l | tr -d ' '; }
sl_count_is() { [ "$(sl_count)" = "$1" ]; }
# sl_id FILE — the conversation id a rollout's name ends with.
sl_id() {
	basename "$1" | sed -E 's/^rollout-[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}-[0-9]{2}-[0-9]{2}-(.*)\.jsonl$/\1/'
}
# sl_lock ID — where the lock on conversation ID lives.
sl_lock() { printf '%s/locks/%s.lock' "$SMOKE_SESSIONS" "$1"; }

# A: one recorded turn, left open.
launch "$SA" 80 24
submit "$SA" "$USER_MSG"
wait_summaries 20.1 "$SA" 1 -S -40 >/dev/null || fail "A's turn never settled"
poll 5 sl_count_is 1 || fail "A recorded no rollout"
orig="$(sl_rollouts | head -1)"
orig_id="$(sl_id "$orig")"
note "A holds $orig_id"
[ -e "$(sl_lock "$orig_id")" ] || fail "A records the conversation without its lock file"

# (a) B on the held conversation.
launch -w "open in another app" "$SB" 80 24 "$APP --continue 'second thoughts'"
b_notice="$(pane "$SB" -S -60)"
dump "(a) B on the conversation A holds — the notice in place of the composer" "$b_notice"
expect_has "$b_notice" -F "$EXPECT_REPLY" "B did not repaint the held conversation's transcript"
expect_has "$b_notice" -F "🔒  $NOTICE" "B shows no 🔒 title row"
expect_has "$b_notice" -E "$NOTICE +r to retry\$" "the title row does not end on 'r to retry'"
expect_has "$b_notice" -F "      Close it there and press R to continue here." "the body is not under the title's words"
expect_has "$b_notice" -F "  r retry · f fork · esc new chat · q quit · ctrl+o transcript" "the hint row is missing or cut"
expect_eq "$(count_bare_prompts "$b_notice")" 0 "B shows a composer prompt under the notice"
expect_lacks "$b_notice" -F "❯ second thoughts" "B sent or showed its startup prompt over a held conversation"
expect_eq "$(count_summaries "$b_notice")" 1 "B ran a turn on a held conversation"
expect_eq "$(sl_count)" 1 "B recorded a file of its own while read-only"
expect_file_lacks "$orig" -F "second thoughts" "B's prompt reached the held file"

# (b) A retry while A still runs.
keys "$SB" r
b_still="$(wait_pane 5 "$SB" -F "Still open in another app")" || fail "a retry while A runs raised no 'Still open in another app' toast"
dump "(b) r while A still holds it" "$b_still"
expect_has "$b_still" -F "$NOTICE" "a retry while A runs closed the notice"
expect_eq "$(count_bare_prompts "$b_still")" 0 "a retry while A runs brought the composer back"

# (c) A quits; the retry takes the conversation over.
keys "$SA" C-c
wait_gone 5 "$SA" || fail "A did not quit on Ctrl+C"
[ -e "$(sl_lock "$orig_id")" ] && fail "A quit and left its lock file behind"
keys "$SB" r
b_taken="$(wait_pane 5 "$SB" -E '^❯ second thoughts')" || fail "the retry after A quit did not bring the composer back with the draft"
dump "(c) r after A quit — taken over, the draft in the composer" "$b_taken"
expect_lacks "$b_taken" -F "$NOTICE" "the notice outlived the takeover"
[ -e "$(sl_lock "$orig_id")" ] || fail "B took the conversation over without its lock"
keys "$SB" Enter
b_turn="$(wait_summaries 20.1 "$SB" 2 -S -60)" || fail "B's turn after the takeover never settled"
dump "(c) B's turn on the conversation it took over" "$b_turn"
wait_file 5 "$orig" -F "second thoughts" || fail "B's turn did not reach the conversation's own file"
expect_eq "$(sl_count)" 1 "the takeover recorded a second file"

# (d) C forks the conversation B now holds.
launch -w "open in another app" "$SC" 80 24 "$APP --continue"
keys "$SC" f
c_forked="$(wait_pane 5 "$SC" -F "Continuing here as a new conversation")" || fail "a fork raised no 'Continuing here as a new conversation' toast"
dump "(d) f in C — the snapshot continues here" "$c_forked"
wait_for 5 "$SC" -E '^❯[[:space:]]*$' || fail "the composer did not come back after the fork"
submit "$SC" "a fork of my own"
c_turn="$(wait_summaries 20.1 "$SC" 3 -S -100)" || fail "C's turn on the fork never settled"
dump "(d) C's turn on its fork" "$c_turn"
poll 5 sl_count_is 2 || fail "the fork recorded no file of its own (got $(sl_count) rollouts)"
fork="$(sl_rollouts | grep -vxF "$orig" | head -1)"
fork_id="$(sl_id "${fork:-none}")"
note "C forked $orig_id into $fork_id"
expect_ne "$fork_id" "$orig_id" "the fork kept the conversation's id"
wait_file 5 "$fork" -F "a fork of my own" || fail "C's turn did not reach the fork's file"
expect_file_has "$fork" -F "$USER_MSG" "the fork's file lacks A's turn"
expect_file_has "$fork" -F "second thoughts" "the fork's file lacks B's turn"
expect_file_lacks "$orig" -F "a fork of my own" "C's turn reached the conversation B holds"
[ -e "$(sl_lock "$fork_id")" ] || fail "C records its fork without a lock of its own"

# (e) A headless resume of the conversation B holds.
hl_out="$(env $CFG_ENV_NOHIST ALTER_ZERO_DUMMY=1 ALTER_ZERO_STARTUP_DELAY_MS=0 ALTER_ZERO_CHUNK_DELAY_MS=0 "$BIN" --resume "$orig" -p "headless try" </dev/null 2>&1)"
hl_rc=$?
dump "(e) a headless --resume of the conversation B holds (exit $hl_rc)" "$hl_out"
expect_eq "$hl_rc" 1 "a headless --resume of a held conversation did not exit 1"
expect_has "$hl_out" -F "$NOTICE (session $orig_id). Close it there and try again." "the headless refusal does not say why"
expect_file_lacks "$orig" -F "headless try" "the refused headless run wrote to the held file"

tmux kill-session -t "$SB" 2>/dev/null
tmux kill-session -t "$SC" 2>/dev/null
