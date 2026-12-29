#!/usr/bin/env bash
# Phase 208 — the composer STANDS STILL while a turn streams above it

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# A model that thinks, says a line and calls a tool commits something and
# settles something every few frames, and the composer paid for each. A commit
# scrolled the whole screen up and wrote the box again a row further down, so a
# terminal that presents a frame before all of it has arrived showed the box
# torn; and a cell that settled shorter than it ran let the box up, until the next
# one pushed it down again a frame or two later. Now the terminal shifts the
# rows itself, inside margins that end above the box
# (docs/architecture/flicker.md *The box is never rewritten*), and the strip
# holds the rows a settled cell gives back for the next one to take
# (docs/architecture/slow-stream.md). They go once nothing has come for half a
# second, or for a second and a half while the model is writing: the turn below
# thinks and then writes five calls, which takes the demo three quarters of one.
#
# The dummy's default turn has every one of those steps. This phase
#   1. records its raw bytes and counts how often the box's rule was written:
#      a whole row of `─`, which nothing else draws;
#   2. watches the footer's row, which may only go down;
#   3. compares what the terminal kept with the same turn in a pane tall
#      enough that nothing ever scrolled: rows that leave through a margin
#      are the ones a terminal could drop on the way to its scrollback.
S208="${S}_steadybox"
S208T="${S}_steadytall"
RAW208="$SMOKE_TMP/steady.raw"
STEADY_APP="env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS ALTER_ZERO_CHUNK_DELAY_MS=${SMOKE_STEADY_CHUNK_MS:-30} $BIN"
launch "$S208" 80 24 "$STEADY_APP"
launch "$S208T" 80 160 "$STEADY_APP"
submit "$S208" "$USER_MSG"
submit "$S208T" "$USER_MSG"
wait_for 5 "$S208" -F "esc to interrupt" || fail "the turn never started"
tmux pipe-pane -t "$S208" -o "cat > $RAW208"

footer_low=0
hops=0
samples=0
while :; do
	vis="$(pane "$S208")"
	samples=$((samples + 1))
	footer_now=$(footer_end "$vis")
	if [ "${footer_now:-0}" -gt 0 ] && [ "$footer_now" -lt "$footer_low" ]; then
		# A capture can read a frame half-parsed, so a hop has to stand a
		# second look: a real one lasts until something else is said.
		again="$(pane "$S208")"
		footer_now=$(footer_end "$again")
		if [ "${footer_now:-0}" -gt 0 ] && [ "$footer_now" -lt "$footer_low" ]; then
			hops=$((hops + 1))
			dump "the box rose from row $footer_low to row $footer_now (sample $samples)" "$again"
			footer_low="$footer_now"
		fi
	fi
	[ "${footer_now:-0}" -gt "$footer_low" ] && footer_low="$footer_now"
	grep -qE "$SUMMARY_RE" <<<"$vis" && break
	if [ "$samples" -gt 1500 ]; then
		fail "the turn did not finish within the sampling budget"
		break
	fi
	sleep 0.02
done
tmux pipe-pane -t "$S208" # close the recording before anything else moves
sleep 0.2
wait_for 20 "$S208T" -E "$SUMMARY_RE" || fail "the same turn in the tall pane never finished"

# 1. the bytes.
rule="$(printf '─%.0s' $(seq 1 70))"
rules=$(grep -o "$rule" "$RAW208" | wc -l)
frames=$(grep -o $'\x1b\[?2026h' "$RAW208" | wc -l)
margins=$(grep -oE $'\x1b\\[1;[0-9]+r' "$RAW208" | wc -l)
note "$samples samples, footer down to row $footer_low, $hops hop(s); $frames frames, $margins scrolled inside margins, the box's rule written $rules time(s)"
[ "$frames" -gt 0 ] || fail "the recorded turn shows no frames (recording broken?)"
[ "$margins" -gt 0 ] || fail "the turn filled the screen and nothing scrolled inside margins"
[ "$rules" -eq 0 ] || fail "the box was written again $rules time(s) by a turn that never changed it"

# 2. the row.
[ "$hops" -eq 0 ] || fail "the composer rose $hops time(s) while the turn ran"
expect_eq "$footer_low" "24" "the turn did not fill the 24-row pane, so nothing here was put to the test"

# 3. what the terminal kept. Durations and clock times differ between the two
# runs, so digits are masked; the live region under the turn is the same in both.
kept() { # SESSION → every row it holds, masked, without the blank ones under the footer
	tmux capture-pane -t "$1" -p -S - | sed -E 's/[0-9]+/N/g; s/[AP]M/M/g; s/ +$//' |
		sed -e :a -e '/^\n*$/{$d;N;ba' -e '}'
}
kept "$S208" >"$SMOKE_TMP/kept"
kept "$S208T" >"$SMOKE_TMP/whole"
if ! cmp -s "$SMOKE_TMP/kept" "$SMOKE_TMP/whole"; then
	diff "$SMOKE_TMP/whole" "$SMOKE_TMP/kept" | head -40
	fail "the scrollback of the 24-row pane is not the turn the tall pane shows"
fi
expect_has "$(cat "$SMOKE_TMP/kept")" -F "$SETTLED_REPLY" "the turn's reply is missing from both panes"
