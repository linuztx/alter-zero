#!/usr/bin/env bash
# Phase 185 — /resume PgUp/PgDn move by the sessions the screen shows
#
# PageUp/PageDown in the /resume picker move the highlight by a page: as
# many sessions as the list shows at once, which the loop measures at each
# draw (docs/sessions/resume.md). Twelve sessions are written by hand in a
# directory of the phase's own; on an 80x24 screen the list holds four
# two-line sessions, so:
#   1. PgDn twice moves the highlight to the fifth, then the ninth session —
#      not the eleventh, as a fixed page of ten would;
#   2. PgUp moves it back to the fifth;
#   3. Ctrl+O's one-line rows fit all twelve, and PgDn reaches the last.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S185="${S}_page"
# A directory of the phase's own, as the app records it (`pwd -P`): the
# picker's Cwd filter lists the sessions recorded in it.
W185="$(cd "$(mktemp -d "$SMOKE_TMP/work.XXXXXX")" && pwd -P)"
P185_DAY="$SMOKE_SESSIONS/2020/01/02"
mkdir -p "$P185_DAY"
# Session N: its meta line and one user message, `conversation N`; the
# lower N was updated later, so the list runs 1 to 12.
for n in $(seq 1 12); do
	id="$(printf '185185%02d' "$n")"
	file="$P185_DAY/rollout-2020-01-02T09-00-$(printf '%02d' "$n")-$id.jsonl"
	{
		printf '{"timestamp":"2020-01-02T09:00:00.000Z","type":"session_meta","payload":{"id":"%s","timestamp":"2020-01-02T09:00:00.000Z","cwd":"%s","model":"dummy_model_name","originator":"alter-zero","version":"0.1.0"}}\n' "$id" "$W185"
		printf '{"timestamp":"2020-01-02T09:00:01.000Z","type":"message","payload":{"role":"user","text":"conversation %s","timestamp":"9:00 AM"}}\n' "$n"
	} >"$file"
	touch -t "$(printf '2020010211%02d' $((59 - n)))" "$file"
done

launch -c "$W185" "$S185" 80 24
submit "$S185" "/resume"
p185_open="$(wait_pane 5 "$S185" -F "1 / 12")"
dump "the picker over twelve sessions" "$p185_open"
expect_has "$p185_open" -F "› conversation 1" "the newest session is not highlighted"

# 1. A page is the four sessions the list shows.
keys "$S185" PageDown
p185_down="$(wait_pane 5 "$S185" -F "5 / 12")"
dump "PgDn — the fifth session" "$p185_down"
expect_has "$p185_down" -F "› conversation 5" "PgDn did not highlight the fifth session"
keys "$S185" PageDown
wait_for 5 "$S185" -F "9 / 12" || fail "a second PgDn did not move four more sessions"

# 2. PgUp the same way back.
keys "$S185" PageUp
p185_up="$(wait_pane 5 "$S185" -F "5 / 12")"
dump "PgUp — back to the fifth" "$p185_up"
expect_has "$p185_up" -F "› conversation 5" "PgUp did not move back four sessions"

# 3. One line a session: all twelve fit, and a page reaches the last.
keys "$S185" C-o
wait_for 5 "$S185" -F "conversation 12" || fail "Ctrl+O did not show every session"
keys "$S185" PageDown
p185_dense="$(wait_pane 5 "$S185" -F "12 / 12")"
dump "Ctrl+O, PgDn — the last session" "$p185_dense"
