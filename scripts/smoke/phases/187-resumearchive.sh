#!/usr/bin/env bash
# Phase 187 — /resume puts a session away with Ctrl+A, lists it under Archived, and brings it back
#
# Ctrl+A in the /resume picker moves the highlighted session's file to the
# sessions root's `archived/` folder (docs/sessions/resume.md): its row
# leaves the list, and the toolbar's Status control lists it under Archived.
# There, Ctrl+A moves it back to the dated folder its name dates it to, and
# Enter moves it back and resumes it. Each move is said where the search
# was, until the next key. A conversation another alter-zero has open stays
# where it is, and the picker says why in red where the search was. Two
# sessions are written by hand in a directory of the phase's own:
#   1. Ctrl+A on the first moves its file to `archived/`, only the second is
#      listed, and the search line says which one went;
#   2. Tab, → shows the Archived list, read from the folder the first time
#      it shows: the first, once, and one archived before the picker opened;
#      the hint is `ctrl+a restore`; Ctrl+A moves the first back to its
#      dated folder, and the search line says so;
#   3. ← back to Active, Ctrl+A puts it away again, → and Enter resume it:
#      the conversation repainted inline, its file back in its dated folder;
#   4. a second alter-zero's picker, while the first has that conversation
#      open, refuses to archive it: the red line, the file where it was, and
#      the next key clears the line.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S187="${S}_archive"
S187B="${S}_archiveB"
# A directory of the phase's own, as the app records it (`pwd -P`): the
# picker's Cwd filter lists the sessions recorded in it.
W187="$(cd "$(mktemp -d "$SMOKE_TMP/work.XXXXXX")" && pwd -P)"
A187_DAY="$SMOKE_SESSIONS/2020/01/02"
A187_ARCHIVE="$SMOKE_SESSIONS/archived"
A187_FIRST="rollout-2020-01-02T09-00-00-18718701.jsonl"
A187_SECOND="rollout-2020-01-02T10-00-00-18718702.jsonl"
A187_OLD="rollout-2020-01-02T08-00-00-18718703.jsonl"

# a187_rollout FILE ID TEXT REPLY — a session from W187: its meta line, a
# user message and a reply.
a187_rollout() {
	{
		printf '{"timestamp":"2020-01-02T09:00:00.000Z","type":"session_meta","payload":{"id":"%s","timestamp":"2020-01-02T09:00:00.000Z","cwd":"%s","model":"dummy_model_name","originator":"alter-zero","version":"0.1.0"}}\n' "$2" "$W187"
		printf '{"timestamp":"2020-01-02T09:00:01.000Z","type":"message","payload":{"role":"user","text":"%s","timestamp":"9:00 AM"}}\n' "$3"
		printf '{"timestamp":"2020-01-02T09:00:02.000Z","type":"message","payload":{"role":"assistant","text":"%s","timestamp":"9:00 AM"}}\n' "$4"
	} >"$A187_DAY/$1"
}
# The session file FILE is in the archive and not in its dated folder, or
# the other way round.
a187_in_archive() { [ -f "$A187_ARCHIVE/$1" ] && [ ! -e "$A187_DAY/$1" ]; }
a187_in_day() { [ -f "$A187_DAY/$1" ] && [ ! -e "$A187_ARCHIVE/$1" ]; }
# A listed row's age, which leads its one line (`2531d ago   the first …`).
A187_AGE='(now|[0-9]+[smhd] ago)'

mkdir -p "$A187_DAY"
a187_rollout "$A187_FIRST" "18718701" "the first conversation" "the first reply"
a187_rollout "$A187_SECOND" "18718702" "the second conversation" "the second reply"
# One put away before the picker opens, which only the archive's read finds.
a187_rollout "$A187_OLD" "18718703" "an older conversation" "an older reply"
mkdir -p "$A187_ARCHIVE"
mv "$A187_DAY/$A187_OLD" "$A187_ARCHIVE/$A187_OLD"
touch -t 202001020900 "$A187_ARCHIVE/$A187_OLD"
# The first was updated last, so it leads the list.
touch -t 202001021100 "$A187_DAY/$A187_FIRST"
touch -t 202001021000 "$A187_DAY/$A187_SECOND"

launch -c "$W187" "$S187" 80 24
submit "$S187" "/resume"
a187_picker="$(wait_pane 5 "$S187" -F "1 / 2 · 100%")"
dump "the picker over the two sessions" "$a187_picker"
expect_has "$a187_picker" -F "Status:  Active  Archived" "the toolbar has no Status control"
expect_has "$a187_picker" -E "› $A187_AGE +the first conversation" "the newest session is not highlighted"
expect_has "$a187_picker" -F "ctrl+a archive" "the picker does not offer Ctrl+A"

# 1. Ctrl+A puts the first away.
keys "$S187" C-a
poll 5 a187_in_archive "$A187_FIRST" || fail "Ctrl+A did not move the session's file to archived/"
a187_archived="$(wait_pane 5 "$S187" -F "1 / 1 · 100%")"
dump "Ctrl+A — the first session put away" "$a187_archived"
expect_has "$a187_archived" -E "› $A187_AGE +the second conversation" "the next session is not highlighted"
expect_has "$a187_archived" -F "Archived “the first conversation”" "the search line does not say which session went"
expect_lacks "$a187_archived" -E "$A187_AGE +the first conversation" "the archived session is still listed"

# 2. The Archived list, read the first time it shows — the session put
# away, once, and the older one — and Ctrl+A there puts the first back.
keys "$S187" Tab Right
a187_list="$(wait_pane 5 "$S187" -F "1 / 2 · 100%")"
dump "Tab, → — the Archived list" "$a187_list"
expect_has "$a187_list" -E "› $A187_AGE +the first conversation" "the session put away does not lead the Archived list"
expect_has "$a187_list" -F "an older conversation" "the Archived list did not read the archive"
expect_lacks "$a187_list" -F "the second conversation" "the Archived list shows an active session"
expect_has "$a187_list" -F "ctrl+a restore" "the Archived list does not offer Ctrl+A to restore"
keys "$S187" C-a
poll 5 a187_in_day "$A187_FIRST" || fail "Ctrl+A under Archived did not move the file back to its dated folder"
a187_restored="$(wait_pane 5 "$S187" -F "Restored “the first conversation”")"
dump "Ctrl+A — restored, the older one left" "$a187_restored"
expect_has "$a187_restored" -F "1 / 1 · 100%" "the restored session is still in the Archived list"
expect_has "$a187_restored" -E "› $A187_AGE +an older conversation" "the older archived session is not highlighted"

# 3. Away again, then Enter under Archived resumes it.
keys "$S187" Left
wait_for 5 "$S187" -F "1 / 2 · 100%" || fail "← did not bring the two sessions back"
keys "$S187" C-a
poll 5 a187_in_archive "$A187_FIRST" || fail "a second Ctrl+A did not put the session away again"
wait_for 5 "$S187" -F "1 / 1 · 100%" || fail "the session put away again is still listed"
keys "$S187" Right
wait_for 5 "$S187" -E "› $A187_AGE +the first conversation" || fail "the Archived list lost the session"
keys "$S187" Enter
a187_resumed="$(wait_pane 5 "$S187" -S -40 -- -F "❯ the first conversation")"
dump "Enter — restored and resumed" "$a187_resumed"
expect_has "$a187_resumed" -F "the first reply" "the resumed conversation is not repainted"
poll 5 a187_in_day "$A187_FIRST" || fail "Enter under Archived did not move the file back before resuming it"

# 4. The first instance has the conversation open now: a second one's
# picker can't put it away.
launch -c "$W187" "$S187B" 80 24
submit "$S187B" "/resume"
wait_for 5 "$S187B" -E "› $A187_AGE +the first conversation" || fail "the second instance's picker does not list the held conversation first"
keys "$S187B" C-a
a187_refused="$(wait_pane 5 "$S187B" -F "Can't archive: this conversation is open in another app")"
dump "Ctrl+A on a conversation open in another alter-zero" "$a187_refused"
expect_has "$a187_refused" -F "1 / 2 · 100%" "a refused session left the list"
a187_in_day "$A187_FIRST" || fail "a conversation open in another alter-zero was moved"
keys "$S187B" Down
wait_for 5 "$S187B" -F "Type to search" || fail "the next key did not clear the refusal"
