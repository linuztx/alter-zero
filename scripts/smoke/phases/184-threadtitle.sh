#!/usr/bin/env bash
# Phase 184 — the thread title on the composer's rule, saved and resumed

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# the thread title (docs/screen/thread-title.md). After every message the
# backend is asked, beside the turn, for the conversation's title, and the
# answer rides the composer's top rule as a lit chip — `── Title ─`. The
# offline demo answers 400 ms after the message, inside its reply's startup
# pause, so a first message's title shows before the reply has streamed a
# word; a follow-up on the same subject keeps it; a new subject renames the
# conversation; the rollout records each change; `--continue` brings the
# title back with the conversation, and its next request asks with it;
# /clear takes it away with the conversation it named; /resume lists the
# conversation under it, and under its first message once the row is off;
# and /worktree's Continue carries it into a new checkout with the
# conversation.
#
# The suite pins the title off (lib.sh); these launches turn it on, with a
# 2.5 s pre-stream pause so the title is read off a turn that has not
# replied yet, and a sessions directory of the phase's own, so `--continue`
# finds this conversation. The prompts select the dummy's plain default turn.
S184="${S}_threadtitle"
TT_SESSIONS="$(mktemp -d "$SMOKE_TMP/threadtitle.XXXXXX")"
TT_APP="env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$TT_SESSIONS ALTER_ZERO_THREAD_TITLE=1 ALTER_ZERO_STARTUP_DELAY_MS=2500 $BIN"
launch "$S184" 100 30 "$TT_APP"

# The composer's top rule, ending in the chip and its one tail glyph.
FIRST_TITLE='─ Current world chess champ ─$'
NEW_TITLE='─ Plan hiking trip to alps ─$'

# 1. The first message is titled before its reply starts: the status line
#    still shows the upload arrow, which the reply's first chunk flips to ↓.
submit "$S184" "who is the current world chess champ"
titled="$(wait_pane 10 "$S184" -E "$FIRST_TITLE")" ||
	fail "the first message's title never reached the composer's rule"
dump "the title, before the reply" "$titled"
expect_has "$titled" -F "↑" "the title arrived after the reply had started (no upload arrow on the status line)"
# The chip is lit in the theme's accent — Catppuccin Mocha's sky, `#89DCEB`,
# SGR `48;2;137;220;235` (docs/rendering/theme.md) — like the agent view's label.
chip_row="$(pane "$S184" -e | grep -F "Current world chess champ" | tail -1)"
expect_has "$chip_row" -F $'\e[48;2;137;220;235m' "the title is not painted on the accent's chip"

# 2. A follow-up on the same subject keeps the title, through its own turn.
#    The turns are counted with the scrollback (an earlier turn's summary
#    scrolls off a 30-row pane); the rule is read off the screen.
wait_summaries 30 "$S184" 1 -S -300 >/dev/null || fail "the first turn never finished"
submit "$S184" "and who was before him?"
wait_summaries 30 "$S184" 2 -S -300 >/dev/null || fail "the follow-up's turn never finished"
kept="$(pane "$S184")"
dump "a follow-up keeps the title" "$kept"
expect_has "$kept" -E "$FIRST_TITLE" "a follow-up on the same subject changed or dropped the title"

# 3. A new subject renames the conversation.
submit "$S184" "now plan a hiking trip to the alps"
renamed="$(wait_pane 10 "$S184" -E "$NEW_TITLE")" ||
	fail "a new subject did not rename the conversation"
dump "a new subject renames it" "$renamed"
expect_lacks "$renamed" -F "Current world chess champ ─" "the old title is still on the rule"
wait_summaries 30 "$S184" 3 -S -300 >/dev/null || fail "the third turn never finished"

# 4. The rollout records each change, newest last — and nothing for the
#    follow-up that kept the title.
tt_rollout="$(find "$TT_SESSIONS" -type f -name 'rollout-*.jsonl' | head -1)"
wait_file 5 "${tt_rollout:-/nonexistent}" -F '"title":"Plan hiking trip to alps"' ||
	fail "the rollout never recorded the new title"
tt_records="$(grep -F '"type":"thread_title"' "${tt_rollout:-/nonexistent}" || true)"
dump "the rollout's title records" "$tt_records"
expect_eq "$(printf '%s\n' "$tt_records" | grep -c .)" "2" "the rollout should hold one title record per change"
expect_has "$(printf '%s\n' "$tt_records" | sed -n 1p)" -F '"title":"Current world chess champ"' "the first record is not the first title"
expect_has "$(printf '%s\n' "$tt_records" | sed -n 2p)" -F '"title":"Plan hiking trip to alps"' "the newest record is not the new title"

# 5. --continue: the conversation comes back under its title, on the rule
#    before anything is said.
tmux send-keys -t "$S184" C-c C-c
wait_gone 5 "$S184" || fail "the first instance did not quit"
tmux kill-session -t "$S184" 2>/dev/null
launch "$S184" 100 30 "$TT_APP --continue"
resumed="$(wait_pane 10 "$S184" -E "$NEW_TITLE")" ||
	fail "--continue did not bring the title back"
dump "--continue" "$resumed"
expect_has "$(pane "$S184" -S -300)" -F "now plan a hiking trip to the alps" "--continue did not bring the conversation back"

# 6. The resumed title is the current one the next request carries: a
#    message sharing its word `alps` keeps it, where an untitled
#    conversation would be named `Alps trail suits beginners`.
submit "$S184" "which alps trail suits beginners"
wait_summaries 30 "$S184" 4 -S -300 >/dev/null || fail "the resumed conversation's turn never finished"
followed="$(pane "$S184")"
dump "a follow-up after --continue" "$followed"
expect_has "$followed" -E "$NEW_TITLE" "the resumed title was not kept across a follow-up on its subject"
expect_lacks "$followed" -F "Alps trail suits beginners" "the follow-up was named as if the conversation had no title"

# 7. /clear takes the title with the conversation: the rule above the
#    prompt is bare again.
submit "$S184" "/clear"
if ! poll 10 eval '! pane_has "$S184" -F "Plan hiking trip to alps"'; then
	fail "/clear left the title on the composer's rule"
fi
cleared="$(pane "$S184")"
dump "after /clear" "$cleared"
above_prompt="$(printf '%s\n' "$cleared" | grep -B1 -E '^❯' | head -1)"
if ! printf '%s\n' "$above_prompt" | grep -qE '^(─)+$'; then
	fail "the composer's top rule is not bare after /clear (got '$above_prompt')"
fi

# 8. /resume lists the conversation /clear left under its title, where its
#    first message was: the recorder ends each write carrying the title
#    with it, and the listing reads the file's tail for it. The search still
#    finds it by what was asked.
TT_ROW='› (now|[0-9]+[smhd] ago) +'
submit "$S184" "/resume"
tt_listed="$(wait_pane 5 "$S184" -E "${TT_ROW}Plan hiking trip to alps")" ||
	fail "/resume did not list the conversation under its title"
dump "/resume lists it by its title" "$tt_listed"
expect_lacks "$tt_listed" -F "who is the current world chess champ" "/resume listed the titled conversation by its first message"
type_text "$S184" "chess champ"
tt_found="$(wait_pane 5 "$S184" -F "Search: chess champ")" ||
	fail "the picker's search never took the query"
dump "searched for what was asked" "$tt_found"
expect_has "$tt_found" -E "${TT_ROW}Plan hiking trip to alps" "the search did not find the titled conversation by its first message"
keys "$S184" Escape
wait_for 5 "$S184" -F "Type to search" || fail "Esc did not clear the picker's search"
keys "$S184" Escape
wait_for 5 "$S184" -E '^❯' || fail "Esc did not close the picker"

tmux send-keys -t "$S184" C-c C-c
wait_gone 5 "$S184" || fail "the resumed instance did not quit"
tmux kill-session -t "$S184" 2>/dev/null

# 9. With the Thread title row off (the suite's own pin), /resume reads no
#    titles: the same conversation is listed by its first message.
launch "$S184" 100 30 "env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$TT_SESSIONS ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN"
submit "$S184" "/resume"
tt_off="$(wait_pane 5 "$S184" -E "${TT_ROW}who is the current world chess champ")" ||
	fail "/resume with titles off did not list the conversation by its first message"
dump "/resume, titles off" "$tt_off"
expect_lacks "$tt_off" -F "Plan hiking trip to alps" "/resume showed a title with the Thread title row off"
keys "$S184" Escape
wait_for 5 "$S184" -E '^❯' || fail "Esc did not close the picker"
tmux send-keys -t "$S184" C-c C-c
wait_gone 5 "$S184" || fail "the instance with titles off did not quit"
tmux kill-session -t "$S184" 2>/dev/null

# 10. /worktree's Continue (docs/sessions/worktree.md) carries the
#    conversation on in a new checkout, in a session built anew: its title
#    crosses with it, on the rule as the copy lands and in the copy's own
#    file. A fixture repository of the phase's own, since a worktree is a
#    checkout of the repository the app runs in.
TT_REPO="$(work_dir titled)"
git -C "$TT_REPO" init -q
git -C "$TT_REPO" config user.name "Smoke Test"
git -C "$TT_REPO" config user.email "smoke@example.invalid"
printf 'committed\n' >"$TT_REPO/README.md"
git -C "$TT_REPO" add README.md
git -C "$TT_REPO" commit -qm "Initial fixture"
TT_WT_SESSIONS="$(mktemp -d "$SMOKE_TMP/threadtitle-wt.XXXXXX")"
tt_wt_rollouts() { find "$TT_WT_SESSIONS" -type f -name 'rollout-*.jsonl' | sort; }
tt_wt_rollouts_are() { [ "$(tt_wt_rollouts | wc -l | tr -d ' ')" = "$1" ]; }
launch -c "$TT_REPO" "$S184" 100 30 "env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$TT_WT_SESSIONS ALTER_ZERO_THREAD_TITLE=1 ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN_ABS"
submit "$S184" "who is the current world chess champ"
wait_pane 10 "$S184" -E "$FIRST_TITLE" >/dev/null ||
	fail "the title never reached the rule before /worktree"
wait_summaries 30 "$S184" 1 -S -300 >/dev/null || fail "the turn before /worktree never finished"
poll 5 tt_wt_rollouts_are 1 || fail "the turn before /worktree recorded no file"
tt_wt_original="$(tt_wt_rollouts | head -1)"
type_text "$S184" "/worktree"
wait_for 5 "$S184" -F "Work in a separate git worktree" || fail "the palette never listed /worktree"
keys "$S184" Enter
wait_for 10 "$S184" -F "Browse worktrees" || fail "/worktree never showed its menu"
keys "$S184" Enter
wait_pane 15 "$S184" -S -60 -- -F "Working directory changed to" >/dev/null ||
	fail "Continue never switched to the new worktree"
landed="$(pane "$S184")"
dump "the conversation carried on in a worktree" "$landed"
expect_has "$landed" -E "$FIRST_TITLE" "the title did not cross with the conversation into the worktree"
poll 5 tt_wt_rollouts_are 2 || fail "the carried conversation got no file of its own"
tt_wt_copy="$(tt_wt_rollouts | grep -vxF "$tt_wt_original" | head -1)"
wait_file 5 "${tt_wt_copy:-/nonexistent}" -F '"title":"Current world chess champ"' ||
	fail "the carried conversation's file never recorded its title"

tmux send-keys -t "$S184" C-c C-c
wait_gone 5 "$S184" || tmux kill-session -t "$S184" 2>/dev/null || true
