#!/usr/bin/env bash
# Phase 200 — shared slash commands and /clear across recorder changes
# A clear replaces the recording, not the live terminals. Exercise the gap
# before the next message, then check discovery and the original file too.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
host="${S}_writer"
a="${S}_first"
b="${S}_second"
work="$(work_dir)"
cmd="env $CFG_ENV_NOHIST ALTER_ZERO_CHUNK_DELAY_MS=50 $BIN_ABS"
launch -c "$work" "$host" 110 36 "$cmd"
submit "$host" '!echo redwood'
wait_for 5 "$host" -F '⎿  redwood' || { fail 'missing original chat'; exit 1; }
file="$(find "$SMOKE_SESSIONS" -name 'rollout-*.jsonl' -type f | head -1)"
for visitor in "$a" "$b"; do
	launch -c "$work" "$visitor" 110 36 "$cmd"
	keys "$visitor" Left
	wait_for 5 "$visitor" -E 'echo redwood +Ready' || { fail 'no live chat'; exit 1; }
	keys "$visitor" Down Enter
	wait_for 5 "$visitor" -F '⎿  redwood' || { fail 'visitor did not join'; exit 1; }
done

# Start on the writer, so a broken visitor key cannot hide a lost socket.
submit "$host" /clear
type_text "$host" '!echo cyp'
if ! shown="$(wait_pane 5 "$a" -F 'echo cyp')"; then
	dump 'visitor after a local /clear' "$shown"
	fail 'clearing on the writer disconnected the joined terminal'
	exit 1
fi
expect_lacks "$(pane "$a" -S -200)" -F 'redwood' 'local /clear left old scrollback'
type_text "$a" 'ress'
wait_for 5 "$b" -F 'echo cypress' || { fail 'the other visitor lost the blank chat'; exit 1; }
keys "$b" Enter
wait_for 5 "$host" -F '⎿  cypress' || { fail 'the new turn did not run on the host'; exit 1; }
wait_for 5 "$a" -F '⎿  cypress' || { fail 'the new recording disconnected the visitor'; exit 1; }
expect_file_lacks "$file" -F 'cypress' 'the old file was reused after /clear'
expect_eq "$(find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | wc -l | tr -d ' ')" 2 'the new chat should have exactly one new recording'

# Both keyboards can use an inline page, including its own Esc and paste.
type_text "$a" /sett
keys "$a" Tab
wait_for 5 "$b" -F 'Hide thinking' || { fail '/settings did not open with Tab'; exit 1; }
keys "$b" Escape
wait_for 5 "$a" -E "$FOOTER_RE" || { fail 'Esc on /settings detached instead of closing'; exit 1; }
submit "$a" /model
wait_for 5 "$a" -F 'Select model' || { fail 'no model picker'; exit 1; }
tmux set-buffer -- 'filtertext'
tmux paste-buffer -p -t "$a"
wait_for 5 "$host" -F 'filtertext' || fail 'paste missed the shared model filter'
keys "$b" C-c
wait_for 5 "$a" -E "$FOOTER_RE" || { fail 'Ctrl+C did not close the shared picker'; exit 1; }
submit "$a" /theme
wait_for 5 "$a" -F 'Select theme' || { fail 'no theme picker'; exit 1; }
type_text "$a" drac
wait_for 5 "$b" -F '→ dracula' || { fail 'no shared theme search'; exit 1; }
keys "$b" Enter
wait_for 5 "$host" -F 'Theme: dracula' || fail 'the original writer did not apply the selected theme'
wait_for 5 "$a" -E "$FOOTER_RE" || { fail 'no composer after /theme'; exit 1; }
submit "$a" /login
wait_for 5 "$a" -F 'Run /login in the original terminal' || fail 'private command was silently swallowed'
submit "$a" /context
wait_for 5 "$a" -F 'Context usage' || { fail '/context did not open after a private command'; exit 1; }
keys "$a" Escape
wait_for 5 "$a" -E "$FOOTER_RE" || { fail 'lost the chat after closing /context'; exit 1; }

# A command highlighted while the visitor is reading Ctrl+O cannot
# consume the Enter behind q. Require a fresh key on the visible palette.
keys "$b" C-o
wait_for 5 "$b" -F 'T R A N S C R I P T' || { fail 'no visitor transcript'; exit 1; }
type_text "$a" /clear
wait_for 5 "$host" -F 'Clear the conversation' || { fail 'no command behind Ctrl+O'; exit 1; }
keys "$b" q Enter
wait_for 5 "$b" -F 'Clear the conversation' || { fail 'closing the transcript ran an unseen /clear'; exit 1; }
keys "$b" C-c
wait_for 5 "$host" -xF '❯' || { fail 'could not clear the draft'; exit 1; }
expect_has "$(pane "$host" -S -200)" -F '⎿  cypress' 'a delayed Enter cleared the history'

# A page without an editable field must not paste into the hidden draft.
submit "$a" /hooks
wait_for 5 "$a" -F 'Before tool execution' || { fail 'no shared hooks menu'; exit 1; }
tmux set-buffer -- 'hidden-draft'
tmux paste-buffer -p -t "$a"
keys "$a" Escape
wait_for 5 "$host" -E "$FOOTER_RE" || { fail 'hooks menu did not close'; exit 1; }
expect_lacks "$(pane "$host")" -F 'hidden-draft' 'pasting in /hooks edited the hidden composer'

# Clear from a visitor mid-turn while the host has its own overlay open.
submit "$a" 'stream some markdown to me'
wait_for 10 "$b" -F 'A markdown tour, streamed slowly' || { fail 'no shared stream'; exit 1; }
keys "$host" C-o
wait_for 5 "$host" -F 'T R A N S C R I P T' || fail 'host did not open its local transcript'
type_text "$a" /clear
wait_for 5 "$b" -F 'Clear the conversation' || { fail 'no shared /clear selection'; exit 1; }
keys "$a" Enter
wait_for 5 "$b" -xF '❯' || { fail 'visitor clear did not restore the composer'; exit 1; }
type_text "$b" '!echo evergreen'
wait_for 5 "$a" -F 'echo evergreen' || { fail 'visitors lost the live chat on /clear'; exit 1; }
expect_has "$(pane "$host")" -F 'T R A N S C R I P T' 'a shared /clear overwrote a local overlay'
keys "$host" q
wait_for 5 "$host" -F 'echo evergreen' || fail 'return to the host did not rebuild the cleared chat'
keys "$a" Enter
for term in "$host" "$a" "$b"; do
	if ! shown="$(wait_pane 6 "$term" -S -200 -- -F '⎿  evergreen')"; then
		dump 'chat after remote /clear' "$shown"
		fail 'could not send from the joined terminal after /clear'
	fi
	expect_lacks "$shown" -Ei 'cypress|redwood|markdown tour|esc to interrupt' 'previous chat survived the reset'
done
expect_eq "$(find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | wc -l | tr -d ' ')" 3 'visitor clear did not start a fresh recording'
keys "$a" Left
wait_for 5 "$a" -E 'echo redwood +Inactive' || fail 'the original rollout still advertises a live writer'
wait_for 5 "$a" -E 'echo evergreen +Ready' || fail 'the new rollout is not available to join'

# A parked writer changes its recording ID too. Its old row must no longer
# be treated as resident or keep the released file out of the saved list.
keys "$host" Left n
wait_for 5 "$host" -E "$FOOTER_RE" || fail 'could not park the writer'
submit "$b" /theme
wait_for 5 "$b" -F 'Select theme' || { fail 'no theme picker on parked chat'; exit 1; }
type_text "$b" nord
keys "$b" Enter
wait_for 5 "$b" -F 'Theme: nord' || fail 'parked theme not applied'
submit "$host" /theme
wait_for 5 "$host" -F '→ nord' || fail 'a parked theme change left the foreground picker stale'
keys "$host" Escape
wait_for 5 "$host" -E "$FOOTER_RE" || fail 'foreground picker did not close'
type_text "$b" /clear
wait_for 5 "$b" -F 'Clear the conversation' || { fail 'missing /clear in the parked chat'; exit 1; }
keys "$b" Enter
wait_for 5 "$b" -xF '❯' || { fail 'parked /clear did not finish'; exit 1; }
submit "$b" '!echo hemlock'
wait_for 5 "$b" -F '⎿  hemlock' || { fail 'parked chat did not remain writable'; exit 1; }
keys "$host" Left
if ! list="$(wait_pane 5 "$host" -E 'echo hemlock +Ready')"; then
	fail 'new prompt missing from the parked chat row'
fi
dump 'writer inventory after parked clear' "$list"
wait_for 5 "$host" -E 'echo evergreen +Inactive' || fail 'stale live row after a parked /clear'
keys "$host" Down Enter
wait_for 5 "$host" -F '⎿  hemlock' || fail 'the writer could not refocus the cleared chat'
submit "$b" /quit
wait_for 5 "$b" -F 'Agent command center' || fail '/quit failed to detach'
expect_has "$(pane "$host")" -E "$FOOTER_RE" 'a joining terminal quit the writer'
