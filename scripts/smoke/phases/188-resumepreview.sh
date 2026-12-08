#!/usr/bin/env bash
# Phase 188 — /resume shows a session's whole conversation with Ctrl+T before resuming it
#
# Ctrl+T in the /resume picker trades the list for the highlighted session's
# transcript, in the picker's own frame (docs/sessions/resume.md): read and
# rendered on a worker, opened on where the conversation left off, paged
# with the transcript pager's keys, and rendered again when the screen's
# width changes under it. Esc goes back to the list as it was; Enter resumes
# the session shown. A session is written by hand in a directory of the
# phase's own — two exchanges, the first answer one long line, the second
# forty list items:
#   1. Ctrl+T opens the preview at the end: the last item and 100%, the
#      first question scrolled off; Home brings the top and 0%;
#   2. at 80 columns the long answer wraps; widened to 120 it is one row;
#   3. Esc, then Ctrl+T and a narrowing back to 80 at once: whether the
#      narrowing lands while the first read is out (it waits for that one,
#      the previews' only worker) or after, the 80-column render is shown;
#   4. Esc is the list again, and Ctrl+T, Enter resume the session: the
#      conversation repainted inline.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S188="${S}_preview"
# A directory of the phase's own, as the app records it (`pwd -P`): the
# picker's Cwd filter lists the sessions recorded in it.
W188="$(cd "$(mktemp -d "$SMOKE_TMP/work.XXXXXX")" && pwd -P)"
P188_DAY="$SMOKE_SESSIONS/2020/01/02"
P188_FILE="rollout-2020-01-02T09-00-00-18818801.jsonl"
P188_LONG="this answer is one long line that wraps on an eighty-column screen and fits whole on a wide one"

# p188_message ROLE TEXT — one message line; TEXT is already JSON-escaped.
p188_message() {
	printf '{"timestamp":"2020-01-02T09:00:01.000Z","type":"message","payload":{"role":"%s","text":"%s","timestamp":"9:00 AM"}}\n' "$1" "$2"
}

mkdir -p "$P188_DAY"
p188_items=""
for i in $(seq -w 1 40); do
	p188_items="${p188_items}- item $i\\n"
done
{
	printf '{"timestamp":"2020-01-02T09:00:00.000Z","type":"session_meta","payload":{"id":"18818801","timestamp":"2020-01-02T09:00:00.000Z","cwd":"%s","model":"dummy_model_name","originator":"alter-zero","version":"0.1.0"}}\n' "$W188"
	p188_message user "the first question"
	p188_message assistant "$P188_LONG"
	p188_message user "the second question"
	p188_message assistant "$p188_items"
} >"$P188_DAY/$P188_FILE"

launch -c "$W188" "$S188" 80 24
submit "$S188" "/resume"
p188_picker="$(wait_pane 5 "$S188" -F "1 / 1 · 100%")"
dump "the picker over the session" "$p188_picker"
expect_has "$p188_picker" -F "ctrl+t transcript" "the picker does not offer Ctrl+T"

# 1. The preview opens on where the conversation left off.
keys "$S188" C-t
p188_end="$(wait_pane 5 "$S188" -F "item 40")"
dump "Ctrl+T — the transcript, at its end" "$p188_end"
expect_has "$p188_end" -F "› the first question" "the preview does not name its session"
expect_has "$p188_end" -F " 100% " "the preview does not open at its end"
expect_has "$p188_end" -F "enter resume · esc back" "the preview's hints are missing"
expect_lacks "$p188_end" -F "❯ the first question" "the preview opened at its top"
keys "$S188" Home
p188_top="$(wait_pane 5 "$S188" -F "❯ the first question")"
dump "Home — the top of the transcript" "$p188_top"
expect_has "$p188_top" -F " 0% " "Home did not reach the top"
expect_lacks "$p188_top" -F "item 40" "the top still shows the end"

# 2. A width change renders it again.
expect_lacks "$p188_top" -F "$P188_LONG" "the long answer fits on one row at 80 columns"
tmux resize-window -t "$S188" -x 120 -y 24
p188_wide="$(wait_pane 5 "$S188" -F "$P188_LONG")"
dump "widened to 120 — the long answer on one row" "$p188_wide"

# 3. A narrowing right after Ctrl+T: the transcript at the new width.
keys "$S188" Escape
wait_for 5 "$S188" -F "Type to search" || fail "Esc did not bring the list back"
keys "$S188" C-t
tmux resize-window -t "$S188" -x 80 -y 24
wait_for 5 "$S188" -F "item 40" || fail "Ctrl+T then a narrowing showed no transcript"
keys "$S188" Home
# The top shown, with the long answer wrapped again. tmux narrows its own
# screen at once but tells the app only as its resize timer allows, one
# resize per 250 ms, and step 2's widening was just now. Until then the
# 120-column frame stands on the narrowed screen, chopped, so the long
# answer isn't whole on a row there either. Only a frame painted at 80
# columns has the answer's wrapped tail on a row of its own and the hint
# row whole.
p188_narrow() {
	local shot
	shot="$(pane "$S188")"
	has "$shot" -F "❯ the first question" &&
		has "$shot" -xF "    fits whole on a wide one" &&
		has "$shot" -xF "  enter resume · esc back"
}
poll 5 p188_narrow || fail "the transcript was not rendered again at 80 columns"
dump "Ctrl+T, then narrowed to 80 — rendered at 80" "$(pane "$S188")"

# 4. Back to the list, then resume from the preview.
keys "$S188" Escape
p188_list="$(wait_pane 5 "$S188" -F "Type to search")"
dump "Esc — the list again" "$p188_list"
expect_has "$p188_list" -F "1 / 1 · 100%" "Esc did not bring the list back"
keys "$S188" C-t
wait_for 5 "$S188" -F "esc back" || fail "a second Ctrl+T did not open the preview"
keys "$S188" Enter
p188_resumed="$(wait_pane 5 "$S188" -S -80 -- -F "❯ the second question")"
dump "Enter — the session resumed" "$p188_resumed"
expect_has "$p188_resumed" -F "item 40" "the resumed conversation is not repainted"
