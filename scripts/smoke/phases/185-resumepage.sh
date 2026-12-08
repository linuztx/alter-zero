#!/usr/bin/env bash
# Phase 185 — /resume PgUp/PgDn move by the sessions the screen shows
#
# PageUp/PageDown in the /resume picker move the highlight by a page: as
# many sessions as the list shows at once, which the loop measures at each
# draw (docs/sessions/resume.md). Thirty sessions are written by hand in a
# directory of the phase's own; on an 80x24 screen the list holds twelve
# one-line sessions once it has scrolled, or four two-line ones, so:
#   1. PgDn twice moves the highlight to the 13th, then the 25th session —
#      not the 11th and 21st, as a fixed page of ten would;
#   2. PgUp moves it back to the 13th;
#   3. Ctrl+O's two-line rows hold four, and PgDn moves to the 17th.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S185="${S}_page"
# A directory of the phase's own, as the app records it (`pwd -P`): the
# picker's Cwd filter lists the sessions recorded in it.
W185="$(cd "$(mktemp -d "$SMOKE_TMP/work.XXXXXX")" && pwd -P)"
P185_DAY="$SMOKE_SESSIONS/2020/01/02"
mkdir -p "$P185_DAY"
# Session N: its meta line and one user message, `conversation N`; the
# lower N was updated later, so the list runs 1 to 30.
for n in $(seq 1 30); do
	id="$(printf '185185%02d' "$n")"
	file="$P185_DAY/rollout-2020-01-02T09-00-$(printf '%02d' "$n")-$id.jsonl"
	{
		printf '{"timestamp":"2020-01-02T09:00:00.000Z","type":"session_meta","payload":{"id":"%s","timestamp":"2020-01-02T09:00:00.000Z","cwd":"%s","model":"dummy_model_name","originator":"alter-zero","version":"0.1.0"}}\n' "$id" "$W185"
		printf '{"timestamp":"2020-01-02T09:00:01.000Z","type":"message","payload":{"role":"user","text":"conversation %s","timestamp":"9:00 AM"}}\n' "$n"
	} >"$file"
	touch -t "$(printf '2020010211%02d' $((59 - n)))" "$file"
done
# The highlighted row of session N: its age leads its one line.
p185_row() { printf '› (now|[0-9]+[smhd] ago) +conversation %s *$' "$1"; }

launch -c "$W185" "$S185" 80 24
submit "$S185" "/resume"
p185_open="$(wait_pane 5 "$S185" -F "1 / 30")"
dump "the picker over thirty sessions" "$p185_open"
expect_has "$p185_open" -E "$(p185_row 1)" "the newest session is not highlighted"

# 1. A page is the twelve sessions the list shows once it has scrolled.
keys "$S185" PageDown
p185_down="$(wait_pane 5 "$S185" -F "13 / 30")"
dump "PgDn — the 13th session" "$p185_down"
expect_has "$p185_down" -E "$(p185_row 13)" "PgDn did not highlight the 13th session"
keys "$S185" PageDown
wait_for 5 "$S185" -F "25 / 30" || fail "a second PgDn did not move twelve more sessions"

# 2. PgUp the same way back.
keys "$S185" PageUp
p185_up="$(wait_pane 5 "$S185" -F "13 / 30")"
dump "PgUp — back to the 13th" "$p185_up"
expect_has "$p185_up" -E "$(p185_row 13)" "PgUp did not move back twelve sessions"

# 3. Two lines a session: a page is four.
keys "$S185" C-o
wait_for 5 "$S185" -F "ctrl+o dense" || fail "Ctrl+O did not switch to two-line rows"
keys "$S185" PageDown
p185_comfortable="$(wait_pane 5 "$S185" -F "17 / 30")"
dump "Ctrl+O, PgDn — the 17th session" "$p185_comfortable"
expect_has "$p185_comfortable" -E "› conversation 17 *$" "PgDn in two-line rows did not highlight the 17th session"
