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
SPIN_CFG="$(mktemp -d)"
APP_SPINNER="env ALTER_ZERO_TELEMETRY=0 ALTER_ZERO_PROJECT_CONFIG=0 ALTER_ZERO_CONFIG_DIR=$SPIN_CFG ALTER_ZERO_CHECKPOINTS=0 ALTER_ZERO_SKILLS_DIR=$SMOKE_SKILLS ALTER_ZERO_HISTORY_FILE=/dev/null ALTER_ZERO_STARTUP_DELAY_MS=2000 $BIN"
tmux new-session -d -s "$S110" -x 90 -y 30 "$APP_SPINNER"
sleep 0.8
tmux send-keys -t "$S110" -l "/spinner"
sleep 0.4
spin_palette="$(tmux capture-pane -t "$S110" -p)"
echo "==== Phase 110: the palette filtered to /spinner ===="
printf '%s\n' "$spin_palette"
expect_has "$spin_palette" -F "Choose the status spinner style" "/spinner is missing from the slash-command palette"
tmux send-keys -t "$S110" Enter
sleep 0.5
spin_open="$(tmux capture-pane -t "$S110" -p)"
echo "==== Phase 110: the picker open (gravity — the default — highlighted, every row live) ===="
printf '%s\n' "$spin_open"
for expect in "Select spinner" "The status line's animation — saved for this directory" \
	"→ gravity" "helix" "wave" "sparkle" "heartbeat" "(5/10)" \
	"Gravity" "${VERB_TURN1}…" "esc to interrupt" "A ball on a steady hop, wall to wall" \
	"↑/↓ to navigate · Type to search · Enter to choose · Esc to cancel"; do
	expect_has "$spin_open" -F "$expect" "the open picker is missing '$expect'"
done
expect_lacks "$spin_open" -E "(^| )(tide|ripple|comet|orbit|bars) " "the five-row window shows the styles past it"
# A fresh config home has no `spinner.json`, so this is the catalog's default
# (docs/screen/spinner.md): the open seats on gravity and gravity wears the ✓.
if ! printf '%s\n' "$spin_open" | grep -F "→ gravity" | grep -qF "✓"; then
	fail "the default style (gravity) does not wear the ✓ on a fresh config home"
fi
# Beside the list: the caption's title shares the first row.
if ! printf '%s\n' "$spin_open" | grep -E "(^| )helix " | grep -qF "Gravity"; then
	fail "the preview is not laid beside the list on 90 columns"
fi
# The three styles in view that fill all eight cells (docs/screen/spinner.md).
# Their rows are LIVE — the ball has moved on from its opening frame by the
# time the pane is captured — so the checks are structural: eight braille cells
# each (U+2800–U+28FF, the bytes E2 A0..A3 80..BF — counted bytewise under
# LC_ALL=C, since a multibyte range in a bracket expression is not portable
# across locales), and the gravity track's bare floor `⣀` under at least six of
# them (the 2×2-dot ball covers at most two cells).
braille_cells() {
	printf '%s' "$1" | LC_ALL=C grep -oE $'\xe2[\xa0-\xa3][\x80-\xbf]' | wc -l
}
# (every row sits behind the indent and the `→ ` marker or its blank width,
# so the name is matched after a space rather than at the line's start)
spin_gravity_row="$(printf '%s\n' "$spin_open" | grep -E "(^| )gravity ")"
spin_helix_row="$(printf '%s\n' "$spin_open" | grep -E "(^| )helix ")"
spin_wave_row="$(printf '%s\n' "$spin_open" | grep -E "(^| )wave ")"
if [ "$(braille_cells "$spin_gravity_row")" -ne 8 ]; then
	fail "the gravity row is not an eight-cell braille track: '$spin_gravity_row'"
fi
if [ "$(printf '%s' "$spin_gravity_row" | grep -oF "⣀" | wc -l)" -lt 6 ]; then
	fail "the gravity track's floor is missing under the ball: '$spin_gravity_row'"
fi
if [ "$(braille_cells "$spin_helix_row")" -ne 8 ]; then
	fail "the helix row is not an eight-cell braille track: '$spin_helix_row'"
fi
if [ "$(braille_cells "$spin_wave_row")" -ne 8 ]; then
	fail "the wave row is not an eight-cell braille track: '$spin_wave_row'"
fi
# What the preview line opens with: the cells between the list's column and the
# verb. (The line shares its row with a list row, whose own spinner comes
# first, so everything up to the last gap of two spaces is dropped.)
preview_spinner() {
	local line
	line="$(printf '%s\n' "$1" | grep -F "${VERB_TURN1}…")"
	line="${line%% "${VERB_TURN1}"*}"
	printf '%s' "${line##*  }"
}
# The preview at the open is the highlighted (default gravity) style: eight
# braille cells, the floor under at least six.
spin_gravity_preview="$(preview_spinner "$spin_open")"
if [ "$(braille_cells "$spin_gravity_preview")" -ne 8 ] ||
	[ "$(printf '%s' "$spin_gravity_preview" | grep -oF "⣀" | wc -l)" -lt 6 ]; then
	fail "the preview does not open with the default gravity track: '$spin_gravity_preview'"
fi
# ↑ to wave: the counter, the preview and the description follow the
# selection — the preview line swaps the floor for the rolling line, which
# rests at most two cells of its eight on the bottom row.
tmux send-keys -t "$S110" Up
sleep 0.4
spin_wave="$(tmux capture-pane -t "$S110" -p)"
echo "==== Phase 110: ↑ previews wave ===="
printf '%s\n' "$spin_wave"
expect_has "$spin_wave" -F "→ wave" "the marker did not follow the selection"
expect_has "$spin_wave" -F "(4/10)" "the counter did not follow the selection"
expect_has "$spin_wave" -F "A steady wave rolling down the track" "the description did not follow the selection"
spin_wave_preview="$(preview_spinner "$spin_wave")"
if [ "$(braille_cells "$spin_wave_preview")" -ne 8 ] ||
	[ "$(printf '%s' "$spin_wave_preview" | grep -oF "⣀" | wc -l)" -gt 3 ]; then
	fail "the preview does not wear the wave after ↑: '$spin_wave_preview'"
fi
# The page is LIVE with no turn running: the preview's spinner must have moved
# between two captures 0.3 s apart. The spinner alone, since a list row and a
# clock share its line and move whether it does or not. Measured on the wave,
# which steps on one dot column every 112 ms and comes round in 1.8 s — so two
# captures that far apart can never show the same frame (the ball can, at the
# instants its ping-pong mirrors).
sleep 0.3
spin_wave_later="$(preview_spinner "$(tmux capture-pane -t "$S110" -p)")"
echo "==== Phase 110: the preview's spinner 0.3 s apart ===="
printf '%s\n%s\n' "$spin_wave_preview" "$spin_wave_later"
if [ "$spin_wave_preview" = "$spin_wave_later" ]; then
	fail "the preview did not animate with no turn running"
fi
# Type-to-search matches descriptions too, which name a style's pace: `fast`
# narrows the list to the three that are, comet first. End goes to the last of
# them, and Enter switches the style.
tmux send-keys -t "$S110" -l "fast"
sleep 0.3
spin_filtered="$(tmux capture-pane -t "$S110" -p)"
echo "==== Phase 110: 'fast' leaves the fast ones ===="
printf '%s\n' "$spin_filtered"
for expect in "→ comet" "orbit" "bars" "(1/3)"; do
	expect_has "$spin_filtered" -F "$expect" "'fast' did not narrow the list to the fast styles: '$expect' is missing"
done
expect_lacks "$spin_filtered" -E "(^| )(tide|ripple|helix|wave|gravity|sparkle|heartbeat) " "'fast' left slower styles listed"
tmux send-keys -t "$S110" End
sleep 0.3
expect_has "$(tmux capture-pane -t "$S110" -p)" -F "→ bars" "End did not go to the last match"
tmux send-keys -t "$S110" Enter
sleep 0.6
spin_after="$(tmux capture-pane -t "$S110" -p)"
echo "==== Phase 110: after Enter — the toast ===="
printf '%s\n' "$spin_after"
expect_has "$spin_after" -F "Spinner: bars" "the switch was not confirmed with a toast"
if ! grep -qF '"spinner": "bars"' "$SPIN_CFG/spinner.json" 2>/dev/null; then
	fail "spinner.json was not written (or holds the wrong style)"
fi
# The very next turn's status line opens with the new style: capture mid
# pre-stream pause (the 2 s startup delay is still running), where the line
# shows the five bars, each at one of its heights, before the verb.
submit "$S110" "$USER_MSG"
sleep 0.9
spin_status="$(tmux capture-pane -t "$S110" -p | grep -F "esc to interrupt")"
echo "==== Phase 110: the status line mid-pause wears bars ===="
printf '%s\n' "$spin_status"
expect_has "$spin_status" -E "^(▁|▂|▃|▄|▅|▆|▇){5} ${VERB_TURN1}…" "the status line did not open with the five bars"
wait_for 15 "$S110" -S -60 -- -F "$SETTLED_REPLY" # let the turn settle before quitting
submit "$S110" "/quit"
sleep 0.6
tmux kill-session -t "$S110" 2>/dev/null
# The persistence half: a fresh process against the same config home opens
# the picker seated on bars, wearing the ✓ (the bootstrap seed).
tmux new-session -d -s "$S110" -x 90 -y 30 "$APP_SPINNER"
sleep 0.8
tmux send-keys -t "$S110" -l "/spinner"
sleep 0.3
tmux send-keys -t "$S110" Enter
sleep 0.5
spin_relaunch="$(tmux capture-pane -t "$S110" -p)"
echo "==== Phase 110: a fresh launch keeps the saved style ===="
printf '%s\n' "$spin_relaunch"
expect_has "$spin_relaunch" -F "→ bars" "the saved style did not seat the highlight on bars after a relaunch"
if ! printf '%s\n' "$spin_relaunch" | grep -F "→ bars" | grep -qF "✓"; then
	fail "the saved style does not wear the ✓ after a relaunch"
fi
tmux kill-session -t "$S110" 2>/dev/null
rm -rf "$SPIN_CFG"
