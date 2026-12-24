#!/usr/bin/env bash
# Phase 110 — the `/spinner` picker

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# the `/spinner` picker (docs/screen/spinner.md). The `/theme`
# picker's layout over the status line's spinner styles, LIVE: a title over
# a dim subtitle, a five-row window over its counter, every row wearing its
# own spinner, the highlighted style previewing as a whole status
# line beside the list on this 90-column pane, both ticking with NO turn
# running (the open picker re-arms the animation
# chain); Enter persists to {config}/spinner.json and confirms with a toast;
# the very next turn's status line opens with the new style; and a second
# process against the same config home LAUNCHES with it. The startup delay is
# long so the status line can be captured mid pre-stream pause (Phase 20's
# trick).
S110="${S}_spinner"
APP_SPINNER="env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=2000 $BIN"
launch "$S110" 90 30 "$APP_SPINNER"
type_text "$S110" "/spinner"
wait_for 5 "$S110" -F "Choose the status spinner style" || fail "missing /spinner palette entry"
keys "$S110" Enter
spin_open="$(wait_pane 5 "$S110" -F "→ gravity")"
dump "gravity selected, with live rows" "$spin_open"
for expect in "Select spinner" "The status line's animation — saved for this directory" \
	"→ gravity" "comet" "wave" "sparkle" "dots" "(2/9)" \
	"Gravity" "$VERB_TURN1…" "esc to interrupt" "Steady · Three staggered bounces" \
	"↑/↓ to navigate · Type to search · Enter to choose · Esc to cancel"; do
	expect_has "$spin_open" -F "$expect" "the open picker is missing '$expect'"
done
expect_lacks "$spin_open" -E "(^| )(blocks|pulse|bars|line) " "the five-row window shows styles past it"
expect_has "$spin_open" -E "comet +.*✦.*Gravity" "the comet and preview title should share a row"
expect_has "$spin_open" -E "→ gravity +(⣤|⠶|⠛){3} ✓" "gravity should open with three dots and the active mark"
# One capture, one clock. The selected row and sample must match at any phase.
gravity="$(awk '$2 == "gravity" {print $3}' <<<"$spin_open")"
expect_has "$spin_open" -F "$gravity $VERB_TURN1…" "the preview and gravity row are out of step"
# Count braille bytes to avoid locale-dependent Unicode ranges in grep.
wave="$(awk '$1 == "wave" {print $2}' <<<"$spin_open")"
if ! LC_ALL=C grep -qE $'^(\xe2[\xa0-\xa3][\x80-\xbf]){8}$' <<<"$wave"; then
	fail "the wave needs eight braille cells: '$wave'"
fi

# Watch the comet itself move. Counting a change to the sample's seconds
# or to the neighbouring sparkle would let a frozen preview pass.
keys "$S110" Up
spin_comet="$(wait_pane 5 "$S110" -F "→ comet")"
dump "comet selected" "$spin_comet"
expect_has "$spin_comet" -F "Steady · A star sweeping a dotted track" "the caption did not follow the selection"
comet="$(awk '$2 == "comet" {print $3}' <<<"$spin_comet")"
expect_has "$spin_comet" -F "$comet $VERB_TURN1…" "the preview does not match the comet row"
comet_moved() {
	local current
	current="$(pane "$S110" | awk -v verb="$VERB_TURN1…" '{for (i=2; i<=NF; i++) if ($i == verb) print $(i-1)}')"
	[[ "$current" == *✦* && "$current" != "$comet" ]]
}
poll 3 comet_moved || fail "the preview did not animate with no turn running"

type_text "$S110" "slow"
slow="$(wait_pane 5 "$S110" -F "(1/3)")"
dump "search by pace" "$slow"
expect_has "$slow" -F "→ wave" "slow should highlight wave"
expect_has "$slow" -F "sparkle" "slow should include sparkle"
expect_has "$slow" -F "pulse" "slow should include pulse"
keys "$S110" Escape
wait_for 5 "$S110" -F "(1/9)" || fail "Esc did not clear the pace filter"

type_text "$S110" "braille"
filtered="$(wait_pane 5 "$S110" -F "(1/1)")"
expect_has "$filtered" -F "→ dots" "'braille' did not narrow the list to dots"
expect_lacks "$filtered" -E "(^| )(comet|gravity|wave|line) " "'braille' left other styles listed"
keys "$S110" Enter
wait_for 5 "$S110" -F "Spinner: dots" || fail "the switch was not confirmed with a toast"
expect_file_has "$SMOKE_CFG/spinner.json" -F '"spinner": "dots"' "spinner.json is missing the new choice"

submit "$S110" "$USER_MSG"
spin_status="$(wait_pane 5 "$S110" -F "esc to interrupt")"
dump "first turn with dots" "$spin_status"
arc='(⠋|⠙|⠸|⢰|⣠|⣄|⡆|⠇)'
expect_has "$spin_status" -E "^$arc $VERB_TURN1…" "the turn did not open with the braille arc"
wait_for 15 "$S110" -S -60 -- -F "$SETTLED_REPLY" || fail "the turn never settled"
submit "$S110" "/quit"
wait_gone 5 "$S110" || fail "the first session did not quit"

launch "$S110" 90 30 "$APP_SPINNER"
submit "$S110" "/spinner"
spin_relaunch="$(wait_pane 5 "$S110" -F "→ dots")"
dump "a fresh launch keeps the saved style" "$spin_relaunch"
expect_has "$spin_relaunch" -E "→ dots +$arc ✓" "the saved style lost its selection or active mark"
