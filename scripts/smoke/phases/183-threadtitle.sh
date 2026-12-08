#!/usr/bin/env bash
# Phase 183 — the thread title on the composer's rule

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# the thread title (docs/screen/thread-title.md). After every message the
# backend is asked, beside the turn, for the conversation's title, and the
# answer rides the composer's top rule as a lit chip — `── Title ─`. The
# offline demo answers 400 ms after the message, inside its reply's startup
# pause, so a first message's title shows before the reply has streamed a
# word; a follow-up on the same subject keeps it; a new subject renames the
# conversation; and /clear takes it away with the conversation it named.
#
# The suite pins the title off (lib.sh); this launch turns it on, with a
# 2.5 s pre-stream pause so the title is read off a turn that has not
# replied yet. The prompts select the dummy's plain default turn.
S183="${S}_threadtitle"
TT_APP="env $CFG_ENV_NOHIST ALTER_ZERO_THREAD_TITLE=1 ALTER_ZERO_STARTUP_DELAY_MS=2500 $BIN"
launch "$S183" 100 30 "$TT_APP"

# The composer's top rule, ending in the chip and its one tail glyph.
FIRST_TITLE='─ Current world chess champ ─$'
NEW_TITLE='─ Plan hiking trip to alps ─$'

# 1. The first message is titled before its reply starts: the status line
#    still shows the upload arrow, which the reply's first chunk flips to ↓.
submit "$S183" "who is the current world chess champ"
titled="$(wait_pane 10 "$S183" -E "$FIRST_TITLE")" ||
	fail "the first message's title never reached the composer's rule"
dump "the title, before the reply" "$titled"
expect_has "$titled" -F "↑" "the title arrived after the reply had started (no upload arrow on the status line)"
# The chip is lit in the theme's accent — Catppuccin Mocha's sky, `#89DCEB`,
# SGR `48;2;137;220;235` (docs/rendering/theme.md) — like the agent view's label.
chip_row="$(pane "$S183" -e | grep -F "Current world chess champ" | tail -1)"
expect_has "$chip_row" -F $'\e[48;2;137;220;235m' "the title is not painted on the accent's chip"

# 2. A follow-up on the same subject keeps the title, through its own turn.
#    The turns are counted with the scrollback (an earlier turn's summary
#    scrolls off a 30-row pane); the rule is read off the screen.
wait_summaries 30 "$S183" 1 -S -300 >/dev/null || fail "the first turn never finished"
submit "$S183" "and who was before him?"
wait_summaries 30 "$S183" 2 -S -300 >/dev/null || fail "the follow-up's turn never finished"
kept="$(pane "$S183")"
dump "a follow-up keeps the title" "$kept"
expect_has "$kept" -E "$FIRST_TITLE" "a follow-up on the same subject changed or dropped the title"

# 3. A new subject renames the conversation.
submit "$S183" "now plan a hiking trip to the alps"
renamed="$(wait_pane 10 "$S183" -E "$NEW_TITLE")" ||
	fail "a new subject did not rename the conversation"
dump "a new subject renames it" "$renamed"
expect_lacks "$renamed" -F "Current world chess champ ─" "the old title is still on the rule"
wait_summaries 30 "$S183" 3 -S -300 >/dev/null || fail "the third turn never finished"

# 4. /clear takes the title with the conversation: the rule above the
#    prompt is bare again.
submit "$S183" "/clear"
if ! poll 10 eval '! pane_has "$S183" -F "Plan hiking trip to alps"'; then
	fail "/clear left the title on the composer's rule"
fi
cleared="$(pane "$S183")"
dump "after /clear" "$cleared"
above_prompt="$(printf '%s\n' "$cleared" | grep -B1 -E '^❯' | head -1)"
if ! printf '%s\n' "$above_prompt" | grep -qE '^(─)+$'; then
	fail "the composer's top rule is not bare after /clear (got '$above_prompt')"
fi

tmux send-keys -t "$S183" C-c C-c
wait_gone 5 "$S183" || tmux kill-session -t "$S183" 2>/dev/null || true
