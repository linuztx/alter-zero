#!/usr/bin/env bash
# Phase 221 — the next message, suggested dim in the empty input box

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# the prompt suggestion (docs/input/prompt-suggestion.md). Once a turn is over
# the backend is asked what its user is likely to send next, and the answer
# stands in the empty input box, dim, where nothing was typed: Tab takes it,
# typing hides it and an empty box shows it again. The offline demo suggests
# the next demo to try, 400 ms after it is asked.
#
# The suite pins it off (lib.sh); this launch turns it on, with a sessions
# directory of its own, so what is saved can be read.
S221="${S}_promptsuggestion"
PS_SESSIONS="$(mktemp -d "$SMOKE_TMP/promptsuggestion.XXXXXX")"
launch "$S221" 100 40 "env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$PS_SESSIONS ALTER_ZERO_PROMPT_SUGGESTION=1 ALTER_ZERO_STARTUP_DELAY_MS=50 ALTER_ZERO_CHUNK_DELAY_MS=1 $BIN"

# The composer's row as it is drawn, colours and all, the caret's column, and
# how many messages of the user's the session file holds.
ps_box() { pane "$S221" -e | grep -F "❯ " | tail -1; }
ps_caret() { tmux display-message -p -t "$S221" '#{cursor_x}'; }
ps_sent() { cat "$PS_SESSIONS"/*/*/*/rollout-*.jsonl 2>/dev/null | grep -cF '"role":"user"'; }
# `dim` in Catppuccin Mocha, `#7F849C`.
PS_DIM=$'\e[38;2;127;132;156m'

# 1. Nothing is suggested before anything was said; after a turn the next
#    message is, dim, with the caret still where typing starts.
expect_lacks "$(pane "$S221")" -F "show me a table" "a message was suggested in an empty conversation"
submit "$S221" "hello there"
ps_first="$(wait_pane 20 "$S221" -E '^❯ show me a table$')" || fail "no message was suggested after the turn"
dump "suggested" "$ps_first"
expect_has "$(ps_box)" -F "${PS_DIM}show me a table" "the suggestion is not dim"
expect_eq "$(ps_caret)" "2" "the suggestion moved the caret"

#    One too long for its row wraps as typed text does, and the box grows
#    for it: every word shows, dim, with the caret on the first.
tmux resize-window -t "$S221" -x 14 -y 40
ps_wrapped() { pane "$S221" | grep -A1 -E '^❯ show me a *$' | grep -qE '^  table *$'; }
poll 10 ps_wrapped || fail "a suggestion wider than the box did not wrap"
dump "wrapped" "$(pane "$S221")"
expect_has "$(pane "$S221" -e | grep -F "table" | tail -1)" -F "${PS_DIM}table" "the suggestion's second row is not dim"
expect_eq "$(ps_caret)" "2" "the wrapped suggestion moved the caret"
tmux resize-window -t "$S221" -x 100 -y 40
wait_for 10 "$S221" -E '^❯ show me a table$' || fail "the suggestion did not go back to one row"

# 2. Typing hides it, and an empty box shows it again.
type_text "$S221" "no"
wait_for 5 "$S221" -E '^❯ no$' || fail "the typed text did not replace the suggestion"
expect_lacks "$(ps_box)" -F "$PS_DIM" "typed text is dim"
keys "$S221" BSpace
wait_for 5 "$S221" -E '^❯ n$' || fail "the suggestion is back over a draft of one letter"
keys "$S221" BSpace
wait_for 5 "$S221" -E '^❯ show me a table$' || fail "an emptied box did not show the suggestion again"

# 3. The `?` band says what Tab does there.
type_text "$S221" "?"
wait_for 5 "$S221" -F "tab to use suggestion" || fail "the shortcuts band does not name the key"
keys "$S221" Escape
wait_gone_text() { ! pane_has "$S221" -F "tab to use suggestion"; }
poll 5 wait_gone_text || fail "Esc did not close the shortcuts band"

# 4. Enter on the empty box sends nothing: only Tab takes a suggestion.
keys "$S221" Enter
sleep 0.3
expect_eq "$(ps_sent)" "1" "Enter on an empty box sent the suggestion"

# 5. Tab takes it, in the terminal's own ink with the caret at its end, and
#    Enter sends it like any message: the demo's table, and the next one.
keys "$S221" Tab
ps_taken() { [ "$(ps_caret)" = "17" ]; }
poll 5 ps_taken || fail "Tab did not put the suggestion in the box"
dump "taken" "$(pane "$S221")"
expect_has "$(ps_box)" -F "❯" "the composer lost its prompt"
expect_lacks "$(ps_box)" -F "$PS_DIM" "a taken suggestion is still dim"
keys "$S221" Enter
wait_summaries 20 "$S221" 2 -S -300 >/dev/null || fail "the taken suggestion was not sent"
expect_eq "$(ps_sent)" "2" "the session file does not hold the message Tab and Enter sent"
wait_for 10 "$S221" -E '^❯ show me a diff$' || fail "the second turn was followed by no suggestion of its own"

# 6. A suggestion is no part of the conversation: the file never has the one
#    that was not taken.
expect_file_lacks "$(find "$PS_SESSIONS" -type f -name 'rollout-*.jsonl' | head -1)" -F "show me a diff" "a suggestion nobody took was saved with the conversation"

# 7. A `!` command moves the conversation past it.
submit "$S221" "!echo done"
wait_for 10 "$S221" -E '⎿ +done' || fail "the shell command never ran"
sleep 0.6
expect_eq "$(count_bare_prompts "$(pane "$S221")")" "1" "a suggestion stands in the box after a ! command"

# 8. /clear takes it with the conversation it was about.
submit "$S221" "hello again"
wait_for 20 "$S221" -E '^❯ show me a diff$' || fail "the turn after a ! command brought no suggestion"
submit "$S221" "/clear"
wait_bare() { ! pane_has "$S221" -F "show me a diff" && [ "$(count_bare_prompts "$(pane "$S221")")" = 1 ]; }
poll 5 wait_bare || fail "/clear left the suggestion in the box"

# 9. A quit while one is being written waits for nothing.
submit "$S221" "hello once more"
wait_summaries 20 "$S221" 1 >/dev/null || fail "the turn after /clear never finished"
submit "$S221" "/quit"
wait_gone 3 "$S221" || fail "/quit waited for the suggestion being written"
