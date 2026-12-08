#!/usr/bin/env bash
# Phase 186 — /archive puts the conversation away, asked first, and starts a new one
#
# `/archive` (docs/sessions/archive.md) asks before it takes the conversation
# off the screen; Yes moves its file to the sessions root's `archived/`
# folder and starts a new conversation as /clear does. In order:
#   1. with nothing said yet, /archive is refused with a toast and records
#      nothing;
#   2. after a turn, /archive asks — the idle warning, No highlighted — and
#      No keeps the conversation on screen and its file where it was;
#   3. Yes clears the screen and its scrollback, confirms with a toast, and
#      moves the file to `archived/`;
#   4. the next turn records a file of its own, and /resume lists the
#      archived conversation under Archived;
#   5. mid-turn, the page warns that the turn will stop, and Yes kills it as
#      /clear does: nothing of it lands on the new screen, and the next turn
#      runs alone.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S186="${S}_archive"
S186B="${S}_archiveB"
# Directories of the phase's own, as the app records them (`pwd -P`): the
# picker's Cwd filter lists the sessions recorded in each.
W186="$(cd "$(mktemp -d "$SMOKE_TMP/work.XXXXXX")" && pwd -P)"
W186B="$(cd "$(mktemp -d "$SMOKE_TMP/work.XXXXXX")" && pwd -P)"
A186_ARCHIVE="$SMOKE_SESSIONS/archived"
A186_TITLE="Archive this conversation?"
A186_IDLE="Are you sure? This will archive the current conversation."
A186_TURN="This will stop the current turn and archive the conversation."
A186_DONE="Conversation archived — restore it from /resume"
A186_FRESH="a fresh start"
A186_AGE='(now|[0-9]+[smhd] ago)'

# The rollout files in the dated folders, and in the archive.
a186_dated() { find "$SMOKE_SESSIONS" -path "$A186_ARCHIVE" -prune -o -type f -name 'rollout-*.jsonl' -print | sort; }
a186_archived() { find "$A186_ARCHIVE" -type f -name 'rollout-*.jsonl' 2>/dev/null | sort; }
# Exactly $2 files in the dated folders and $3 in the archive ($1 unused, so
# poll reads it as a label).
a186_counts() {
	[ "$(a186_dated | wc -l | tr -d ' ')" = "$2" ] && [ "$(a186_archived | wc -l | tr -d ' ')" = "$3" ]
}

launch -c "$W186" "$S186" 80 24

# 1. Nothing said yet: nothing to archive.
type_text "$S186" "/archive"
wait_for 5 "$S186" -F "Archive the conversation and start a new one" ||
	fail "the palette never listed /archive"
keys "$S186" Enter
a186_empty="$(wait_pane 5 "$S186" -F "Nothing to archive")" || fail "/archive with nothing said was not refused"
dump "/archive with nothing said" "$a186_empty"
expect_lacks "$a186_empty" -F "$A186_TITLE" "/archive with nothing said asked anyway"
a186_files_empty="$(a186_dated | wc -l | tr -d ' ')"

# 2. A turn, then /archive answered No.
submit "$S186" "$USER_MSG"
wait_summaries 20.1 "$S186" 1 -S -40 >/dev/null || fail "the first turn never settled"
a186_original="$(a186_dated | head -1)"
type_text "$S186" "/archive"
wait_for 5 "$S186" -F "Archive the conversation and start a new one" ||
	fail "the palette never listed /archive after a turn"
keys "$S186" Enter
a186_asked="$(wait_pane 5 "$S186" -F "$A186_TITLE")" || fail "/archive did not ask"
dump "/archive after a turn — the question" "$a186_asked"
expect_has "$a186_asked" -F "$A186_IDLE" "the idle warning is missing"
expect_has "$a186_asked" -F "❯ 1. No, don't archive" "No is not highlighted when the page opens"
expect_has "$a186_asked" -F "2. Yes, archive" "the Yes row is missing"
expect_has "$a186_asked" -F "Return to the current conversation." "No's description is missing"
keys "$S186" Enter
a186_kept="$(wait_pane 5 "$S186" -F "dummy_model_name ·")" || fail "No did not bring the composer back"
dump "No — the conversation kept" "$a186_kept"
expect_lacks "$a186_kept" -F "$A186_TITLE" "No left the page open"
# The conversation is longer than the screen: its first message is in the
# scrollback.
expect_has "$(pane "$S186" -S -60)" -F "❯ $USER_MSG" "No took the conversation off the screen"
expect_eq "$(a186_archived | wc -l | tr -d ' ')" "0" "No archived the conversation"
[ -f "${a186_original:-/nonexistent}" ] || fail "No moved the conversation's file"

# 3. Yes: the file goes to the archive, the screen to a new conversation.
type_text "$S186" "/archive"
wait_for 5 "$S186" -F "Archive the conversation and start a new one" ||
	fail "the palette never listed /archive a second time"
keys "$S186" Enter
wait_for 5 "$S186" -F "$A186_TITLE" || fail "/archive did not ask a second time"
keys "$S186" Down
a186_yes="$(wait_pane 5 "$S186" -F "/resume lists it under Archived.")" || fail "Yes's description is missing"
dump "↓ — Yes highlighted" "$a186_yes"
expect_has "$a186_yes" -F "❯ 2. Yes, archive" "↓ did not highlight Yes"
keys "$S186" Enter
a186_done="$(wait_pane 5 "$S186" -F "$A186_DONE")" || fail "Yes never confirmed the archive"
dump "Yes — archived" "$a186_done"
a186_done_scrollback="$(pane "$S186" -S -200)"
poll 5 a186_counts counts 0 1 || fail "Yes did not move the file into archived/"
a186_away="$(a186_archived | head -1)"

# 4. The next turn records a file of its own; /resume lists the archived
# conversation under Archived.
submit "$S186" "$A186_FRESH"
wait_summaries 20.1 "$S186" 1 -S -40 >/dev/null || fail "the turn after the archive never settled"
poll 5 a186_counts counts 1 1 || fail "the turn after the archive did not record a file of its own"
a186_next="$(a186_dated | head -1)"
type_text "$S186" "/resume"
wait_for 5 "$S186" -F "Resume a saved chat" || fail "the palette never listed /resume"
keys "$S186" Enter
wait_for 5 "$S186" -F "Status:  Active  Archived" || fail "/resume did not open the picker"
keys "$S186" Tab Right
a186_listed="$(wait_pane 5 "$S186" -E "› $A186_AGE +$USER_MSG")" || fail "the Archived list does not lead with the archived conversation"
dump "/resume, Archived" "$a186_listed"
tmux kill-session -t "$S186" 2>/dev/null

# 5. Mid-turn: the warning, and the kill.
launch -c "$W186B" "$S186B" 80 24
submit "$S186B" "$USER_MSG"
wait_for 5 "$S186B" -F "Happy" || fail "the reply never started streaming"
type_text "$S186B" "/archive"
wait_for 5 "$S186B" -F "Archive the conversation and start a new one" ||
	fail "the palette never listed /archive mid-turn"
keys "$S186B" Enter
a186_midturn="$(wait_pane 5 "$S186B" -F "$A186_TURN")" || fail "/archive mid-turn did not warn that the turn will stop"
dump "/archive mid-turn — the warning" "$a186_midturn"
expect_has "$a186_midturn" -F "esc to interrupt" "the running turn's status left the screen under the page"
keys "$S186B" 2
a186_killed="$(wait_pane 5 "$S186B" -F "$A186_DONE")" || fail "Yes mid-turn never confirmed the archive"
dump "2 — archived mid-turn" "$a186_killed"
poll 5 a186_counts counts 1 2 || fail "Yes mid-turn did not move the file into archived/"
submit "$S186B" "again please"
a186_again="$(wait_summaries 20.1 "$S186B" 1 -S -40)" || fail "the turn after a mid-turn archive never settled"
dump "the next turn, alone" "$a186_again"
tmux kill-session -t "$S186B" 2>/dev/null

# Phase 186: /archive.
expect_eq "$a186_files_empty" "0" "a refused /archive recorded a file"
expect_lacks "$a186_done" -F "❯ $USER_MSG" "the archived conversation is still on screen"
expect_lacks "$a186_done_scrollback" -F "❯ $USER_MSG" "the archived conversation is still one scroll up"
expect_has "$a186_done" -F "dummy_model_name ·" "the composer did not come back after the archive"
expect_ne "${a186_away:-}" "" "no file in the archive"
expect_eq "$(basename "${a186_away:-/nonexistent}")" "$(basename "${a186_original:-/nonexistent}")" "the archive holds another file than the conversation's"
expect_file_has "${a186_away:-/nonexistent}" -F "\"text\":\"$USER_MSG\"" "the archived file lost its conversation"
expect_file_has "${a186_away:-/nonexistent}" -F "$EXPECT_REPLY" "the archived file lost its reply"
expect_file_lacks "${a186_away:-/nonexistent}" -F "$A186_FRESH" "the turn after the archive reached the archived file"
expect_file_has "${a186_next:-/nonexistent}" -F "$A186_FRESH" "the turn after the archive is not in its own file"
expect_file_lacks "${a186_next:-/nonexistent}" -F "\"text\":\"$USER_MSG\"" "the new conversation's file holds the archived one"
expect_lacks "$a186_listed" -F "$A186_FRESH" "the Archived list shows the conversation being recorded"
expect_lacks "$a186_killed" -F "❯ $USER_MSG" "the conversation archived mid-turn is still on screen"
expect_lacks "$a186_killed" -F "Conversation interrupted" "a mid-turn archive recorded an interrupt — it must kill, as /clear does"
expect_eq "$(count_msg_lines "$a186_again" "$USER_MSG")" "0" "the conversation archived mid-turn came back"
expect_eq "$(count_summaries "$a186_again")" "1" "the killed turn's summary landed beside the next turn's"
# The killed turn's reply opened `● Happy`; the next turn's does not.
expect_lacks "$a186_again" -F "● Happy" "the killed turn's reply leaked onto the new screen"

