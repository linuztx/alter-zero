#!/usr/bin/env bash
# Phase 213 — an emoji made of several characters leaves no gap and no mark behind

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Terminals disagree on the columns an emoji like ⚠️ or 1️⃣ takes, and a frame
# that wrote only the cells that changed took the buffer's word for it
# (docs/rendering/table-streaming.md *Wide glyphs*). tmux 3.4 keeps the frame of
# 1️⃣ (U+20E3) in the emoji's second column, blank in the buffer before and
# after, so emptying the draft left the mark beside the prompt. It also marks
# the column after ⚠️ as the emoji's own and, when that is next drawn over,
# blanks the one before it: a hole in the composer's rule. Other versions of
# tmux pass either way.
S213="${S}_emojirow"
WARNING=$'\xe2\x9a\xa0\xef\xb8\x8f'
FRAME=$'\xe2\x83\xa3'
KEYCAP=$'1\xef\xb8\x8f'"$FRAME"
paste_text() {
	tmux set-buffer -b emojirow "$1"
	tmux paste-buffer -p -b emojirow -t "$S213"
}
# The rule is drawn again over the emoji's row where the whole screen scrolls;
# a terminal that scrolls inside margins would move it there instead.
launch "$S213" 60 20 "env ALTER_ZERO_SCROLL_MARGINS=0 $APP"
composer="$(tmux display-message -p -t "$S213" '#{cursor_y}')"
row=$((composer + 1)) # 1-based, the prompt's own

paste_text "$KEYCAP one"
wait_for 5 "$S213" -E "^❯ 1.*one$" || fail "the keycap never reached the composer"
dump "a keycap in the draft" "$(pane "$S213")"
keys "$S213" C-u
emptied="$(wait_row 5 "$S213" "$row" "❯")" || fail "emptying the draft left something behind on its row: '$(sed -n "${row}p" <<<"$emptied")'"
dump "the draft emptied" "$emptied"

paste_text "one"$'\n'"x"
wait_row 5 "$S213" "$((row + 1))" "  x" >/dev/null || fail "the draft never took its second row"
paste_text "$WARNING"
wait_for 5 "$S213" -F "  x$WARNING" || fail "the draft's second row never showed the emoji"
dump "an emoji on the draft's second row" "$(pane "$S213")"
keys "$S213" BSpace BSpace BSpace
wait_row 5 "$S213" "$row" "❯ one" >/dev/null || fail "the draft did not go back to one row"
rule="$(printf '─%.0s' $(seq 1 60))"
shrunk="$(wait_row 5 "$S213" "$((row + 1))" "$rule")" || fail "the rule under the draft has a gap where the emoji was: '$(sed -n "$((row + 1))p" <<<"$shrunk")'"
dump "back to one row" "$shrunk"
