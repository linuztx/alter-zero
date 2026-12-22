#!/usr/bin/env bash
# Phase 206 — a recap is waiting when the user comes back

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# The recap nobody asks for (docs/slash-commands/recap.md *While you are
# away*). With the user away for the Auto recap row's wait it is asked for
# once, and shows only when it is there to read. The suite pins the wait off
# (lib.sh); this launch sets it to a second. A tmux session nobody is
# attached to reports no focus, so the phase types the terminal's own
# reports in: `ESC [ I` for focus gained, `ESC [ O` for lost.
S206="${S}_away"
AW_CELL='^● Recap$'
AW_RAW="$SMOKE_TMP/away.raw"
# The wait and the 1.5 s the demo takes over a recap, with room to spare: how
# long nothing has to land for there to be no recap coming.
AW_SETTLED=4
AW_APP="env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=100 ALTER_ZERO_CHUNK_DELAY_MS=5 ALTER_ZERO_AUTO_RECAP_SECS=1 $BIN_ABS"
# A repository, for the /worktree switch of step 3.
AW_REPO="$(work_dir app)"
git -C "$AW_REPO" init -q
git -C "$AW_REPO" config user.name "Smoke Test"
git -C "$AW_REPO" config user.email "smoke@example.invalid"
git -C "$AW_REPO" commit -q --allow-empty -m "Initial fixture"

# cells SESSION — how many recaps the conversation holds, scrollback included.
cells() { pane "$1" -S -400 | grep -cE "$AW_CELL"; }
cells_are() { [ "$(cells "$1")" = "$2" ]; }
# newest_rollout — the session file written last; recorded FILE N — it holds
# exactly N recaps.
newest_rollout() { find "$SMOKE_SESSIONS" -name 'rollout-*.jsonl' -exec ls -t {} + | head -1; }
recorded() { [ "$(grep -c '"text":"Recap' "$1")" = "$2" ]; }
# turn N — send message N and wait for its turn to finish.
turn() {
	submit "$S206" "table number $1"
	wait_summaries 30 "$S206" "$1" -S -400 >/dev/null || fail "turn $1 never finished"
}

# The raw bytes from the first one on, to see the terminal asked for its
# focus and told to stop.
: >"$AW_RAW"
launch -n -c "$AW_REPO" "$S206" 90 40 "until [ -e $SMOKE_TMP/go ]; do sleep 0.05; done; exec $AW_APP"
tmux pipe-pane -t "$S206" -o "cat >> $AW_RAW"
touch "$SMOKE_TMP/go"
wait_for 10 "$S206" -E '^❯' || fail "the app never came up"

# 1. Two turns are easily remembered: well past the wait, nothing.
turn 1
turn 2
sleep "$AW_SETTLED"
too_early="$(cells "$S206")"

# 2. After the third, a terminal that says nothing of its focus is taken at
#    its last key. The recap shows only as a cell: no row, no toast. The
#    session file is no newer for it, since --continue goes by that.
turn 3
rollout="$(newest_rollout)"
: >"$SMOKE_TMP/third"
seen_row=no
away=""
for _ in $(seq 1 100); do
	away="$(pane "$S206")"
	has "$away" -F "Recapping" && seen_row=yes
	has "$away" -E "$AW_CELL" && break
	sleep 0.1
done
dump "written while nobody was there" "$away"
poll 5 recorded "$rollout" 1 || fail "the recap was not saved with the conversation"
newer=no
[ "$rollout" -nt "$SMOKE_TMP/third" ] && newer=yes
# …once: the same absence is not recapped again.
sleep "$AW_SETTLED"
once="$(cells "$S206")"

# 3. A focused terminal has somebody at it, however still they are, and the
#    session a /worktree switch starts still knows: the terminal has nothing
#    new to tell it.
keys "$S206" -H 1b 5b 49
turn 4
turn 5
submit "$S206" "/worktree"
wait_for 10 "$S206" -F "Browse worktrees" || fail "/worktree never showed its menu"
keys "$S206" Enter
wait_for 15 "$S206" -S -60 -- -F "Working directory changed to" || fail "the session never moved to the new checkout"
sleep "$AW_SETTLED"
watching="$(cells "$S206")"
#    Losing it starts the wait.
keys "$S206" -H 1b 5b 4f
poll 10 cells_are "$S206" 2 || fail "no recap after the terminal lost the focus"
left="$(pane "$S206")"
dump "after the focus was lost" "$left"

# 4. The focus coming back is not a key: nothing is typed, and the app goes
#    on as it was. Quitting hands the terminal back quiet, before the hooks
#    and teardown that can keep it: ahead of the other modes, which go last.
keys "$S206" -H 1b 5b 49
type_text "$S206" "back again"
back="$(wait_pane 5 "$S206" -E '^❯ back again *$')" || fail "a focus report was typed into the composer"
dump "back" "$back"
expect_file_has "$AW_RAW" -aF $'\e[?1004h' "the terminal was never asked to report its focus"
expect_file_lacks "$AW_RAW" -aF $'\e[?1004l' "focus reports were turned off while the app ran"
keys "$S206" C-c C-c C-c
wait_gone 5 "$S206" || fail "the app did not quit"
wait_file 5 "$AW_RAW" -aF $'\e[?2004l' || fail "the app did not hand the terminal back"
case "$(tr -d '\000' <"$AW_RAW")" in
*$'\e[?1004l'*$'\e[?2004l'*) ;;
*) fail "the terminal still reported its focus while the app shut down" ;;
esac

# 5. A page open over the box is no reason to go without, even one too tall
#    for the terminal, whose top flows into scrollback: the recap waits in the
#    session, and closing the page shows it.
rollout="$(newest_rollout)"
S206B="${S}_awaypage"
launch -c "$(find "$SMOKE_CFG/worktrees" -mindepth 2 -maxdepth 2 -name app)" "$S206B" 90 14 "$AW_APP --continue"
wait_for 10 "$S206B" -E '^❯' || fail "the conversation did not come back"
for n in 6 7; do
	submit "$S206B" "table number $n"
	wait_summaries 30 "$S206B" "$n" -S -400 >/dev/null || fail "turn $n never finished"
done
submit "$S206B" "/hooks"
wait_for 5 "$S206B" -F "Esc to cancel" || fail "/hooks never opened"
poll 10 recorded "$rollout" 3 || fail "no recap was written under an open page"
under="$(pane "$S206B")"
under_cells="$(cells "$S206B")"
dump "recapped under a flowing page" "$under"
keys "$S206B" Escape
poll 5 cells_are "$S206B" 3 || fail "closing the page did not show the recap"
closed="$(pane "$S206B" -S -400)"
dump "the page closed" "$(pane "$S206B")"

note "away: three turns first, silent until it lands, once an absence, never at a focused terminal"
expect_eq "$too_early" "0" "a two-turn conversation was recapped"
expect_has "$away" -F "  ⎿  You last asked for “table number 3”." "nothing was written while the user was away"
expect_eq "$seen_row" "no" "a recap nobody asked for took a row in the strip"
expect_eq "$newer" "no" "a recap nobody asked for made the conversation the newest one"
expect_eq "$once" "1" "one absence was recapped twice"
expect_eq "$watching" "1" "a focused terminal was recapped"
expect_has "$left" -F "  ⎿  You last asked for “table number 5”." "the recap after the focus was lost is not the newest one"
expect_eq "$(printf '%s\n' "$under" | head -1)" "  Hooks" "the page fits the terminal; this step needs one that flows"
expect_has "$under" -F "Esc to cancel" "the recap tore the open page"
expect_eq "$under_cells" "2" "the recap was painted under an open page"
expect_has "$closed" -F "  ⎿  You last asked for “table number 7”." "the recap written under the page is not the newest one"
expect_lacks "$closed" -F "Esc to cancel" "rows of the page were left behind"
