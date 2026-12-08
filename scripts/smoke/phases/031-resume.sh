#!/usr/bin/env bash
# Phase 31 — /resume SESSION RECORDING + PICKER

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# /resume SESSION RECORDING + PICKER (docs/sessions/resume.md). Every
# conversation records to a rollout JSONL file under ALTER_ZERO_SESSIONS_DIR
# (created lazily on the first user message — the session_meta line first). A
# second launch's /resume opens the full-screen session picker (the "Resume a
# previous session" title, the Filter/Sort toolbar, a "Type to search" line,
# the saved session's `› {age}  {preview}` row; inside a checkout, → on the
# Filter control steps to Repo, which lists the repository's sessions from
# other directories too, each naming its directory; Ctrl+O makes the rows two
# lines, the directory and branch under each title; Ctrl+E opens the
# highlighted one on its details and latest messages); Enter loads
# the conversation back inline — the old
# exchange repainted from the file — and a follow-up turn APPENDS to the SAME
# file (still exactly one rollout). /clear then starts a FRESH file: the next
# message must land in a second rollout, the resumed one untouched.
S31="${S}_resume"
RESUME_DIR="$(mktemp -d "$SMOKE_TMP/sessions.XXXXXX")"
RAPP="env $CFG_ENV ALTER_ZERO_SESSIONS_DIR=$RESUME_DIR ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN"
# The app runs in a checkout of the phase's own — a `.git` directory whose
# HEAD names `main` — so the Repo filter has a repository to offer wherever
# the suite runs from. A physical path (`pwd -P`), as the app records it.
REPO31="$(cd "$(mktemp -d "$SMOKE_TMP/checkout.XXXXXX")" && pwd -P)"
mkdir -p "$REPO31/.git" "$REPO31/sub"
printf 'ref: refs/heads/main\n' >"$REPO31/.git/HEAD"
# The rollouts the app wrote, leaving out the two written by hand below.
recorded_rollouts() {
	find "$RESUME_DIR" -type f -name 'rollout-*.jsonl' ! -path '*/2020/01/02/*' | wc -l | tr -d ' '
}
launch -c "$REPO31" "$S31" 80 24 "$RAPP"
submit "$S31" "$USER_MSG"
wait_summaries 20.1 "$S31" 1 -S -40 >/dev/null # instance 1, turn 1 settles
tmux send-keys -t "$S31" C-c # quit instance 1 (empty composer)
sleep 0.4
tmux kill-session -t "$S31" 2>/dev/null
resume_files_after_one="$(recorded_rollouts)"
resume_first_file="$(find "$RESUME_DIR" -type f -name 'rollout-*.jsonl' | head -1)"
resume_file_head="$(head -c 600 "$resume_first_file" 2>/dev/null)"
echo "==== recorded rollout head (instance 1's session file) ===="
printf '%s\n' "$resume_file_head"
# Two sessions from elsewhere in the checkout, written by hand on a day long
# past: one from before sessions recorded a repository, run in the
# checkout's `old` directory, then one from its `sub` directory that
# recorded the repository and a branch. The Cwd filter hides both; Repo
# lists both.
repo31_day="$RESUME_DIR/2020/01/02"
mkdir -p "$repo31_day"
{
	printf '{"timestamp":"2020-01-02T09:00:00.000Z","type":"session_meta","payload":{"id":"smoke-31-old","timestamp":"2020-01-02T09:00:00.000Z","cwd":"%s","model":"dummy_model_name","originator":"alter-zero","version":"0.1.0"}}\n' "$REPO31/old"
	printf '{"timestamp":"2020-01-02T09:00:01.000Z","type":"message","payload":{"role":"user","text":"from before repositories","timestamp":"9:00 AM"}}\n'
} >"$repo31_day/rollout-2020-01-02T09-00-00-31313130.jsonl"
{
	printf '{"timestamp":"2020-01-02T10:00:00.000Z","type":"session_meta","payload":{"id":"smoke-31-sub","timestamp":"2020-01-02T10:00:00.000Z","cwd":"%s","model":"dummy_model_name","originator":"alter-zero","version":"0.1.0","git":{"branch":"feat/sub","repo":"%s"}}}\n' "$REPO31/sub" "$REPO31/.git"
	printf '{"timestamp":"2020-01-02T10:00:01.000Z","type":"message","payload":{"role":"user","text":"from the sub folder","timestamp":"10:00 AM"}}\n'
} >"$repo31_day/rollout-2020-01-02T10-00-00-31313131.jsonl"
launch -c "$REPO31" "$S31" 80 24 "$RAPP"
tmux send-keys -t "$S31" -l "/resume"
sleep 0.3
tmux send-keys -t "$S31" Enter # run the palette's highlighted /resume
sleep 0.6
resume_picker="$(tmux capture-pane -t "$S31" -p)"
echo "==== captured pane (/resume — the session picker on the alt screen) ===="
printf '%s\n' "$resume_picker"
# → on the focused Filter control: Repo, the repository's three sessions —
# the one recorded here, the one from `sub`, the older one from `old`. Two
# more → pass All and come back to Cwd, which lists the one again.
tmux send-keys -t "$S31" Right
resume_repo="$(wait_pane 5 "$S31" -F "1 / 3 · 100%")"
echo "==== captured pane (→ — the Repo filter) ===="
printf '%s\n' "$resume_repo"
# Ctrl+O: two lines a session, the directory and branch under each title —
# remembered in resume.json — and back to one line.
tmux send-keys -t "$S31" C-o
resume_comfortable="$(wait_pane 5 "$S31" -F "ctrl+o dense")"
echo "==== captured pane (Ctrl+O — the two-line rows) ===="
printf '%s\n' "$resume_comfortable"
resume_density_saved="$(cat "$SMOKE_CFG/resume.json" 2>/dev/null)"
tmux send-keys -t "$S31" C-o
wait_for 5 "$S31" -F "ctrl+o comfortable" || fail "a second Ctrl+O did not switch back to one-line rows"
tmux send-keys -t "$S31" Right Right
wait_for 5 "$S31" -F "1 / 1 · 100%" || fail "two more → did not bring the Filter back to Cwd"
# Ctrl+E: the highlighted session opens on its details and where its
# conversation left off, read from the file's tail on a worker — the reply's
# closing hand-off is its last line. A second Ctrl+E folds it back.
tmux send-keys -t "$S31" C-e
resume_expanded="$(wait_pane 5 "$S31" -F "$SETTLED_REPLY")"
echo "==== captured pane (Ctrl+E — the expanded session) ===="
printf '%s\n' "$resume_expanded"
tmux send-keys -t "$S31" C-e
wait_for 5 "$S31" -F "ctrl+e expand" || fail "a second Ctrl+E did not fold the session back"
tmux send-keys -t "$S31" Enter # resume the highlighted session
sleep 0.8
resume_loaded="$(tmux capture-pane -t "$S31" -p -S -60)"
echo "==== captured pane (Enter — the saved conversation repainted inline) ===="
printf '%s\n' "$resume_loaded"
submit "$S31" "again please"
# The follow-up turn: the loaded summary plus its own make two.
resume_appended="$(wait_summaries 20.1 "$S31" 2 -S -200)"
echo "==== captured pane (follow-up turn on the resumed session) ===="
printf '%s\n' "$resume_appended"
resume_files_after_append="$(recorded_rollouts)"
# 20 KB, not 2: one turn's records now carry a numbered read and a diff, so a
# small tail no longer reaches back to the user message that opened it.
resume_appended_tail="$(tail -c 20000 "$resume_first_file" 2>/dev/null)"
tmux send-keys -t "$S31" -l "/clear"
sleep 0.3
tmux send-keys -t "$S31" Enter
sleep 0.4
submit "$S31" "fresh session"
wait_for 20.1 "$S31" -S -40 -- -E "^$SUMMARY_RE" # the post-/clear turn (the only summary on the cleared screen)
sleep 0.3
resume_files_after_clear="$(recorded_rollouts)"
tmux kill-session -t "$S31" 2>/dev/null

# Phase 31: /resume — record a session, pick it, load it, append to it.
if [ "$resume_files_after_one" != "1" ]; then
	fail "instance 1 should have recorded exactly one rollout file, found $resume_files_after_one"
fi
expect_has "$resume_file_head" -F '"type":"session_meta"' "the rollout file does not open with a session_meta line"
expect_has "$resume_file_head" -F "\"git\":{\"branch\":\"main\",\"repo\":\"$REPO31/.git\"}" "the rollout does not record the checkout it began in"
expect_has "$resume_picker" -F "Resume a previous session" "/resume did not open the session picker (no title)"
expect_has "$resume_picker" -F "Type to search" "the picker's search line placeholder is missing"
expect_has "$resume_picker" -F "Filter:  Cwd  Repo  All" "the picker's Filter control is missing, or offers no Repo inside a checkout"
expect_lacks "$resume_picker" -F "from the sub folder" "the Cwd filter listed a session from another directory"
expect_has "$resume_repo" -F "from the sub folder" "the Repo filter did not list the repository's session from another directory"
expect_has "$resume_repo" -E "/sub +from the sub folder" "the Repo filter's row from another directory does not name it"
expect_has "$resume_comfortable" -E "/sub +⎇ feat/sub" "the two-line row from another directory does not name it and its branch"
expect_has "$resume_repo" -F "from before repositories" "the Repo filter did not list an older session from inside the checkout"
expect_has "$resume_repo" -F "$USER_MSG" "the Repo filter dropped the session recorded here"
expect_has "$resume_picker" -F "Sort:  Updated  Created" "the picker's Sort control is missing"
expect_has "$resume_picker" -E "ago|now" "the picker shows no humanized session age (neither '…s ago' nor 'now')"
expect_has "$resume_picker" -E "› (now|[0-9]+[smhd] ago) +$USER_MSG" "the saved session's row ('› {age}  $USER_MSG') is not listed"
expect_has "$resume_picker" -F "enter resume" "the picker's key hints are missing"
expect_has "$resume_comfortable" -F "› from the sub folder" "Ctrl+O did not switch the picker to two-line rows, the title first"
expect_has "$resume_density_saved" -F '"density": "comfortable"' "Ctrl+O's density was not remembered in resume.json"
expect_has "$resume_expanded" -E "⌄ (now|[0-9]+[smhd] ago) +$USER_MSG" "Ctrl+E did not expand the highlighted session"
expect_has "$resume_expanded" -E "│ Session: +[0-9a-z]" "the expanded session shows no id"
expect_has "$resume_expanded" -F "│ Branch:     main" "the expanded session does not name the branch it began on"
expect_has "$resume_expanded" -E "│ Updated: +(just now|[0-9]+ seconds? ago) · [0-9]{4}-[0-9]{2}-[0-9]{2} " "the expanded session's last change is not dated"
expect_has "$resume_expanded" -F "│ ❯ $USER_MSG" "the expanded session did not show the user's message"
expect_has "$resume_expanded" -F "└   $SETTLED_REPLY" "the expanded session did not show where its conversation left off"
expect_has "$resume_loaded" -F "❯ $USER_MSG" "resuming did not repaint the saved user message inline"
expect_has "$resume_loaded" -F "$EXPECT_REPLY" "resuming did not repaint the saved assistant reply inline"
expect_has "$resume_appended" -F "❯ again please" "the follow-up turn on the resumed session never ran"
if [ "$resume_files_after_append" != "1" ]; then
	fail "the follow-up turn should append to the SAME rollout file, found $resume_files_after_append files"
fi
expect_has "$resume_appended_tail" -F "again please" "the resumed rollout file did not gain the follow-up message"
if [ "$resume_files_after_clear" != "2" ]; then
	fail "/clear should start a fresh rollout file (expected 2 files, found $resume_files_after_clear)"
fi
