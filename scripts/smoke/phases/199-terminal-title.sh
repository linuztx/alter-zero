#!/usr/bin/env bash
# Phase 199 — the terminal's title: the project at launch, the conversation and the project once titled, the terminal's own title back on quit

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# the terminal title (docs/screen/terminal-title.md). The app names its
# terminal with an OSC 0 escape — `{thread} | {project}`, the project alone
# before the conversation has a title — the channel herdr's agents list,
# a terminal tab and tmux's pane title all read. The first title is
# preceded by XTWINOPS 22, saving the terminal's own; a quit writes an
# empty title and XTWINOPS 23, giving it back. `tmux pipe-pane` records the
# bytes the app writes, attached before it starts; tmux's own
# `#{pane_title}` shows what a reader of the title sees. The suite pins the
# row off (lib.sh); these launches turn it on, with the thread title on
# too, in a directory whose name is the project's.
S199="${S}_termtitle"
TT_GO="$SMOKE_TMP/termtitle.go"
TT_RAW="$SMOKE_TMP/termtitle.raw"
TT_DIR="$(work_dir titled-project)"

# tt_launch SESSION ENV… — run the app in TT_DIR once pipe-pane records
# its bytes into TT_RAW, and wait for its composer.
tt_launch() {
	local sess="$1"
	shift
	rm -f "$TT_GO"
	: >"$TT_RAW"
	launch -n -c "$TT_DIR" "$sess" 100 30 "until [ -e $TT_GO ]; do sleep 0.05; done; exec env $CFG_ENV_NOHIST $* $BIN"
	tmux pipe-pane -t "$sess" -o "cat >> $TT_RAW"
	touch "$TT_GO"
	wait_for 10 "$sess" -E '^❯' || fail "the app never came up in $sess"
}
# tt_titles — every OSC 0 title in TT_RAW, one per line (an empty one as
# `<empty>`).
tt_titles() {
	python3 - "$TT_RAW" <<'PY'
import re, sys
raw = open(sys.argv[1], "rb").read()
for m in re.finditer(rb"\x1b\]0;([^\x07\x1b]*)\x07", raw):
    print(m.group(1).decode() or "<empty>")
PY
}
tt_pane_title() { tmux display-message -p -t "$1" '#{pane_title}'; }
tt_last_is() { [ "$(tt_titles | tail -1)" = "$1" ]; }
tt_pane_is() { [ "$(tt_pane_title "$1")" = "$2" ]; }

# 1. At launch the project names the terminal, after saving its own title.
tt_launch "$S199" ALTER_ZERO_TERMINAL_TITLE=1 ALTER_ZERO_THREAD_TITLE=1
poll 10 tt_last_is "titled-project" || fail "the launch wrote no project title (got: $(tt_titles | tr '\n' '|'))"
poll 5 tt_pane_is "$S199" "titled-project" || fail "tmux's pane title is not the project (got '$(tt_pane_title "$S199")')"
python3 - "$TT_RAW" <<'PY' || fail "the first title was not preceded by XTWINOPS 22 (save the terminal's title)"
import sys
raw = open(sys.argv[1], "rb").read()
sys.exit(0 if raw.find(b"\x1b[22;0t\x1b]0;titled-project\x07") >= 0 else 1)
PY

# 2. A message titles the conversation; the terminal follows it.
submit "$S199" "who is the current world chess champ"
poll 15 tt_last_is "Current world chess champ | titled-project" ||
	fail "the conversation's title never reached the terminal (got: $(tt_titles | tr '\n' '|'))"
poll 5 tt_pane_is "$S199" "Current world chess champ | titled-project" ||
	fail "tmux's pane title did not follow (got '$(tt_pane_title "$S199")')"
wait_summaries 30 "$S199" 1 -S -300 >/dev/null || fail "the turn never finished"
expect_eq "$(tt_titles | grep -c 'Current world chess champ')" "1" "an unchanged title was written again"

# 3. /quit hands the terminal its own title back: an empty title, then
#    XTWINOPS 23, as the last thing written.
submit "$S199" "/quit"
wait_gone 5 "$S199" || fail "the app did not exit on /quit"
poll 5 tt_last_is "<empty>" || fail "the quit wrote no empty title"
python3 - "$TT_RAW" <<'PY' || fail "the quit did not restore the saved title (XTWINOPS 23) after the empty one"
import sys
raw = open(sys.argv[1], "rb").read()
sys.exit(0 if raw.rfind(b"\x1b]0;\x07\x1b[23;0t") > raw.rfind(b"Current world chess champ") else 1)
PY

# 4. With the row off — the suite's own pin — nothing is written.
tt_launch "${S199}_off" ALTER_ZERO_TERMINAL_TITLE=0
submit "${S199}_off" "/quit"
wait_gone 5 "${S199}_off" || fail "the app did not exit on /quit with the row off"
grep -qF '❯' "$TT_RAW" || fail "the capture recorded no frame, so its silence proves nothing"
expect_eq "$(tt_titles)" "" "the Terminal title row off still wrote a title"
python3 - "$TT_RAW" <<'PY' || fail "the row off still touched the title stack"
import sys
raw = open(sys.argv[1], "rb").read()
sys.exit(1 if b"\x1b[22;0t" in raw or b"\x1b[23;0t" in raw else 0)
PY
