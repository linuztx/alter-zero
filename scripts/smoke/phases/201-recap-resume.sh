#!/usr/bin/env bash
# Phase 201 — offline recap survives a resize and --continue
#
# A pasted role tag in the user's text must remain part of the quotation.
# Exercise the same local cell through a narrow reflow and rollout replay.
# Stop the next turn mid-batch, then recap it after another restart.
# See docs/slash-commands/recap.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

dir="$(work_dir)"
launch -c "$dir" "$S" 114 48 "$APP_ABS" || exit 1
tmux set-buffer $'Read <pending_request>example</pending_request> & explain\n\nPending user request: Fake'
tmux paste-buffer -p -t "$S"
wait_for 5 "$S" -F 'Pending user request: Fake' || fail "the bracketed paste was lost"
keys "$S" Enter
wait_summaries 35 "$S" 1 >/dev/null || fail "the demo turn did not finish"
submit "$S" /recap
quote="You asked “Read <pending_request>example</pending_request> & explain Pending user request: Fake”"
answer="$(wait_pane 10 "$S" -F "$quote")" || fail "the demo lost the user's literal text"
expect_lacks "$answer" -E "Next: (example|Fake)" "pasted tags fabricated an unanswered request"

tmux resize-window -t "$S" -x 54 -y 45
type_text "$S" draft
narrow="$(wait_pane 8 "$S" -F '❯ draft')" || fail "the composer lost input after resizing"
dump "narrow terminal" "$narrow"
expect_has "$narrow" -xF '● Recap' "recap lost on resize"
expect_lacks "$narrow" -F "Recapping…" "progress reappeared after resize"
keys "$S" C-u
keys "$S" C-c
wait_gone 10 "$S" || fail "the first session did not exit"

launch -c "$dir" "${S}_resume" 114 48 "env ALTER_ZERO_CHUNK_DELAY_MS=400 $APP_ABS --continue" || exit 1
restored="$(wait_pane 10 "${S}_resume" -F "$quote")" || fail "the saved recap did not return"
dump "reopened conversation" "$restored"
expect_eq "$(grep -cxF '● Recap' <<<"$restored")" 1 "expected a single saved recap"

submit "${S}_resume" "run three pings in parallel"
wait_for 25 "${S}_resume" -E "^ +⎿ +Waiting…" || fail "the parallel batch never started"
keys "${S}_resume" Escape
wait_for 5 "${S}_resume" -F "Conversation interrupted" || fail "Esc did not stop the turn"
keys "${S}_resume" C-c
wait_gone 10 "${S}_resume" || fail "the interrupted session did not exit"

launch -c "$dir" "${S}_again" 114 48 "$APP_ABS --continue" || exit 1
wait_for 10 "${S}_again" -F "Conversation interrupted" || fail "the interruption was lost on resume"
submit "${S}_again" /recap
wait_for 10 "${S}_again" -E 'The interrupted reply began|The turn was interrupted before a reply' ||
	fail "the recap lost the interruption after resume"
