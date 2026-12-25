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
	"→ gravity" "helix" "ripple" "orbit" "cradle" "(5/11)" \
	"Gravity" "${VERB_TURN1}…" "esc to interrupt" "A ball hopping wall to wall at a steady pace" \
	"↑/↓ to navigate · Type to search · Enter to choose · Esc to cancel"; do
	expect_has "$spin_open" -F "$expect" "the open picker is missing '$expect'"
done
expect_lacks "$spin_open" -E "(^| )(tide|breath|heartbeat|whirl|tempo|meteor) " "the five-row window shows the styles past it"
# A fresh config home has no `spinner.json`, so this is the catalog's default
# (docs/screen/spinner.md): the open seats on gravity and gravity wears the ✓.
if ! printf '%s\n' "$spin_open" | grep -F "→ gravity" | grep -qF "✓"; then
	fail "the default style (gravity) does not wear the ✓ on a fresh config home"
fi
# Beside the list: the caption's title shares the first row.
if ! printf '%s\n' "$spin_open" | grep -E "(^| )helix " | grep -qF "Gravity"; then
	fail "the preview is not laid beside the list on 90 columns"
fi
# The spinner on a style's own row, and the one the sample status line opens
# with: the run of glyphs after the name, and the one before the verb.
spin_row() { printf '%s\n' "$1" | sed -nE "s/^ +(→ )?$2 +([^ ]+) .*/\\2/p"; }
spin_preview() { printf '%s\n' "$1" | sed -nE "s/.* ([^ ]+) ${VERB_TURN1}….*/\\1/p"; }
# The rows are LIVE — the ball has moved on from its opening frame by the time
# the pane is captured — so the checks are structural (docs/screen/spinner.md): eight
# braille cells for the two wide styles that never leave one unlit (U+2800–
# U+28FF, the bytes E2 A0..A3 80..BF — counted bytewise under LC_ALL=C, since
# a multibyte range in a bracket expression is not portable across locales),
# and the gravity track's bare floor `⣀` under at least six of its own (the
# 2×2-dot ball covers at most two cells), which no strand of helix ever draws.
braille_cells() {
	printf '%s' "$1" | LC_ALL=C grep -oE $'\xe2[\xa0-\xa3][\x80-\xbf]' | wc -l
}
floor_cells() { printf '%s' "$1" | grep -oF "⣀" | wc -l; }
for style in gravity helix; do
	if [ "$(braille_cells "$(spin_row "$spin_open" "$style")")" -ne 8 ]; then
		fail "the $style row is not eight braille cells: '$(spin_row "$spin_open" "$style")'"
	fi
done
if [ "$(floor_cells "$(spin_row "$spin_open" gravity)")" -lt 6 ]; then
	fail "the gravity track's floor is missing under the ball: '$(spin_row "$spin_open" gravity)'"
fi
if [ "$(floor_cells "$(spin_row "$spin_open" helix)")" -ne 0 ]; then
	fail "the helix row wears the gravity track: '$(spin_row "$spin_open" helix)'"
fi
# The preview at the open is the highlighted (default gravity) style.
if [ "$(braille_cells "$(spin_preview "$spin_open")")" -ne 8 ] ||
	[ "$(floor_cells "$(spin_preview "$spin_open")")" -lt 6 ]; then
	fail "the preview does not open with the gravity track: '$(spin_preview "$spin_open")'"
fi
# ↑↑ to helix: the marker, the counter, the preview and the description follow
# the selection.
tmux send-keys -t "$S110" Up
tmux send-keys -t "$S110" Up
sleep 0.4
spin_helix="$(tmux capture-pane -t "$S110" -p)"
echo "==== Phase 110: ↑↑ previews helix ===="
printf '%s\n' "$spin_helix"
expect_has "$spin_helix" -F "→ helix" "the marker did not follow the selection"
expect_has "$spin_helix" -F "(3/11)" "the counter did not follow the selection"
expect_has "$spin_helix" -F "Two strands in a slow twist round each other" "the description did not follow the selection"
if [ "$(braille_cells "$(spin_preview "$spin_helix")")" -ne 8 ] ||
	[ "$(floor_cells "$(spin_preview "$spin_helix")")" -ne 0 ]; then
	fail "the preview does not wear the helix after ↑↑: '$(spin_preview "$spin_helix")'"
fi
# The page is LIVE with no turn running: the preview's spinner must have moved
# between two captures 0.3 s apart. Measured on the helix, which takes a new
# shape at least every 130 ms and shows the same one again only half a turn —
# a second and a half — later.
spin_preview_a="$(spin_preview "$spin_helix")"
sleep 0.3
spin_preview_b="$(spin_preview "$(tmux capture-pane -t "$S110" -p)")"
echo "==== Phase 110: the preview's spinner 0.3 s apart ===="
printf '%s\n%s\n' "$spin_preview_a" "$spin_preview_b"
if [ "$spin_preview_a" = "$spin_preview_b" ]; then
	fail "the preview did not animate with no turn running"
fi
# Type-to-search matches descriptions too, and every one names its style's
# pace: `fast` narrows to the three quick ones, the first highlighted; Enter
# switches the style.
tmux send-keys -t "$S110" -l "fast"
sleep 0.3
spin_filtered="$(tmux capture-pane -t "$S110" -p)"
expect_has "$spin_filtered" -F "→ whirl" "'fast' did not highlight the first of the quick styles"
expect_has "$spin_filtered" -F "(1/3)" "'fast' did not narrow the list to the three quick styles"
expect_lacks "$spin_filtered" -E "(^| )(helix|ripple|gravity|orbit|cradle) " "'fast' left slower styles listed"
tmux send-keys -t "$S110" Enter
sleep 0.6
spin_after="$(tmux capture-pane -t "$S110" -p)"
echo "==== Phase 110: after Enter — the toast ===="
printf '%s\n' "$spin_after"
expect_has "$spin_after" -F "Spinner: whirl" "the switch was not confirmed with a toast"
if ! grep -qF '"spinner": "whirl"' "$SPIN_CFG/spinner.json" 2>/dev/null; then
	fail "spinner.json was not written (or holds the wrong style)"
fi
# The very next turn's status line opens with the new style: capture mid
# pre-stream pause (the 2 s startup delay is still running), where the line
# opens with the ring's two cells, one of which may be unlit, and no floor.
submit "$S110" "$USER_MSG"
sleep 0.9
spin_status="$(tmux capture-pane -t "$S110" -p | grep -F "esc to interrupt")"
echo "==== Phase 110: the status line mid-pause wears the whirl ===="
printf '%s\n' "$spin_status"
case "$(braille_cells "$spin_status")" in
1 | 2) ;;
*) fail "the status line does not open with the whirl's two cells: '$spin_status'" ;;
esac
expect_lacks "$spin_status" -F "⣀" "the status line still opens with the gravity track"
wait_for 15 "$S110" -S -60 -- -F "$SETTLED_REPLY" # let the turn settle before quitting
submit "$S110" "/quit"
sleep 0.6
tmux kill-session -t "$S110" 2>/dev/null
# The persistence half: a fresh process against the same config home opens
# the picker seated on whirl, wearing the ✓ (the bootstrap seed).
tmux new-session -d -s "$S110" -x 90 -y 30 "$APP_SPINNER"
sleep 0.8
tmux send-keys -t "$S110" -l "/spinner"
sleep 0.3
tmux send-keys -t "$S110" Enter
sleep 0.5
spin_relaunch="$(tmux capture-pane -t "$S110" -p)"
echo "==== Phase 110: a fresh launch keeps the saved style ===="
printf '%s\n' "$spin_relaunch"
expect_has "$spin_relaunch" -F "→ whirl" "the saved style did not seat the highlight on whirl after a relaunch"
if ! printf '%s\n' "$spin_relaunch" | grep -F "→ whirl" | grep -qF "✓"; then
	fail "the saved style does not wear the ✓ after a relaunch"
fi
tmux kill-session -t "$S110" 2>/dev/null
rm -rf "$SPIN_CFG"
