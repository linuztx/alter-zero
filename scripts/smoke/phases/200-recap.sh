#!/usr/bin/env bash
# Phase 200 — /recap commits where the conversation stands, and refuses while a turn runs

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The conversation recap (docs/sessions/recap.md). With nothing said, /recap
# says so in a toast. After a turn, /recap shows `● Recapping…` in the strip
# while the offline demo writes its recap (800 ms), then commits a local
# notice — the bold `Recap` heading over the summary in the `⎿` gutter — that
# the rollout keeps and `--continue` brings back. Mid-turn, /recap is
# refused with a toast and the turn runs on. The terminal's focus reports
# reach the app as events, never as text in the composer.
#
# The suite pins the automatic recap off (lib.sh); its 30-minute wait is
# held by `recap::tests` and `app::tests::recap`, not by a phase.
S200="${S}_recap"
RC_SESSIONS="$(mktemp -d "$SMOKE_TMP/recap.XXXXXX")"
RC_APP="env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$RC_SESSIONS $BIN"
launch "$S200" 100 30 "$RC_APP"

# 1. Nothing to recap yet.
submit "$S200" "/recap"
empty="$(wait_pane 5 "$S200" -F "Nothing to recap")" ||
	fail "/recap on an empty conversation raised no toast"
dump "nothing to recap" "$empty"

# 2. Focus reports are events: a lost and a regained focus leave the
#    composer empty.
tmux send-keys -t "$S200" -H 1b 5b 4f
tmux send-keys -t "$S200" -H 1b 5b 49
type_text "$S200" "x"
wait_for 5 "$S200" -E '^❯ x$' || fail "a focus report reached the composer as text"
tmux send-keys -t "$S200" BSpace

# 3. After a turn, /recap shows its row, then commits the recap.
submit "$S200" "who is the current world chess champ"
wait_summaries 30 "$S200" 1 -S -300 >/dev/null || fail "the turn never finished"
submit "$S200" "/recap"
running="$(wait_pane 5 "$S200" -F "Recapping…")" ||
	fail "the recap showed no row while it was written"
dump "recapping" "$running"
recap="$(wait_pane 10 "$S200" -F "This offline demo conversation covered 1 request")" ||
	fail "the recap never landed"
dump "the recap" "$recap"
expect_has "$recap" -E '^● Recap$' "the recap has no heading cell"
expect_has "$recap" -E '^  ⎿  This offline demo conversation' "the summary does not hang under the heading"
expect_lacks "$recap" -F "Recapping…" "the row outlived the recap"

# 4. The rollout keeps the recap as a local notice.
rc_rollout="$(find "$RC_SESSIONS" -type f -name 'rollout-*.jsonl' | head -1)"
wait_file 5 "${rc_rollout:-/nonexistent}" -F 'This offline demo conversation covered 1 request' ||
	fail "the rollout never recorded the recap"

# 5. Mid-turn, /recap is refused and the turn runs on.
tmux send-keys -t "$S200" C-c C-c
wait_gone 5 "$S200" || fail "the first instance did not quit"
tmux kill-session -t "$S200" 2>/dev/null
launch "$S200" 100 30 "env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$RC_SESSIONS ALTER_ZERO_STARTUP_DELAY_MS=3000 $BIN --continue"
wait_for 10 "$S200" -F "This offline demo conversation covered 1 request" ||
	fail "--continue did not bring the recap back"
submit "$S200" "and who was before him?"
wait_for 5 "$S200" -F "esc to interrupt" || fail "the second turn never started"
submit "$S200" "/recap"
busy="$(wait_pane 5 "$S200" -F "/recap is disabled while a task is in progress")" ||
	fail "/recap mid-turn raised no refusal"
dump "recap refused mid-turn" "$busy"
wait_summaries 30 "$S200" 2 -S -300 >/dev/null || fail "the refused /recap stopped the turn"
