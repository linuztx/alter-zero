#!/usr/bin/env bash
# Phase 214 — /cd moves the session to another directory, the conversation with it, and back
#
# `/cd` (docs/sessions/cd.md) moves the session on the same screen. In order:
#   1. sent while a turn runs it is refused in a toast, stays in the box and
#      reaches the turn neither as a message nor as a queued one; sent again
#      once the turn is over, it moves;
#   2. into a subdirectory of the repository, the conversation carries on in
#      a file of its own: a fork whose meta names the new directory, and whose
#      notice tells the model where it is and where it was; the project's
#      setting and permission mode hold;
#   3. a directory that isn't there is refused in a toast over the draft;
#   4. out of the repository, into a directory whose name has a space, picked
#      from the ones listed under the path. Its `.git` says that it is the
#      project's, as one in an unpacked archive can, and is not believed: the
#      setting is that directory's own, and so is its stricter permission
#      mode. The footer names it, a `!` command runs there, and the /cd is in
#      the input history;
#   5. `/cd -` goes back, to the project's setting but not to its looser mode,
#      with what was typed right behind it in the box there, and `/cd .` goes
#      nowhere;
#   6. a quit: the exit hint starts with -C, since the shell is still where
#      the app was launched;
#   7. before anything was said, a bare /cd from the palette goes home with a
#      new conversation, which a toast says and nothing records; there Tab
#      completes a path, and Enter follows it. The run's --permission-mode
#      holds through both, over the modes saved for those directories.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S214="${S}_cd"
# The home as the app reads its cwd, symlinks resolved: a temp root behind one
# (macOS's) would keep `~` off the footer.
SMOKE_HOME="$(cd "$SMOKE_HOME" && pwd -P)"
export HOME="$SMOKE_HOME"
CD_REPO="$(work_dir app)"
CD_SITE="$(work_dir "My Site")"
git -C "$CD_REPO" init -q
mkdir -p "$CD_REPO/src"
printf 'gitdir: ../app/.git\n' >"$CD_SITE/.git"
CD_HISTORY="$SMOKE_TMP/history.jsonl"
# A knob the project changed (docs/config/per-directory-state.md): it follows
# the session within the repository, and not out of it.
cat >"$SMOKE_CFG/settings.json" <<SETTINGS
{ "projects": { "$CD_REPO": { "error_retry": 5 } } }
SETTINGS
# The permission mode saved for each directory (docs/tools/permissions.md). The
# suite pins one by variable, which these launches unset.
cat >"$SMOKE_CFG/permissions.json" <<PERMISSIONS
{ "projects": {
  "$CD_REPO": { "mode": "edit" },
  "$CD_SITE": { "mode": "manual" },
  "$HOME": { "mode": "manual" }
} }
PERMISSIONS
CD_ENV="env -u ALTER_ZERO_PERMISSION_MODE ${CFG_ENV/ALTER_ZERO_PERMISSION_MODE=manual/}"

cd_files() { find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | sort; }
cd_count() { cd_files | wc -l | tr -d ' '; }
# The file recorded since the last call, into CD_FILE.
CD_SEEN=""
CD_FILE=""
cd_unseen() {
	CD_FILE="$(cd_files | grep -vxF "$CD_SEEN" | head -1)"
	[ -n "$CD_FILE" ]
}
cd_recorded() {
	poll 5 cd_unseen || fail "$1 recorded no file of its own"
	CD_SEEN="$CD_SEEN"$'\n'"$CD_FILE"
}
# A rollout's meta field ($2), and its system notes, one a line.
cd_meta() {
	head -1 "${1:-/dev/null}" | python3 -c 'import json, sys; print(json.loads(sys.stdin.read() or "{}").get("payload", {}).get(sys.argv[1], ""))' "$2"
}
cd_notes() {
	python3 - "${1:-/dev/null}" <<'PY'
import json, sys
for line in open(sys.argv[1]):
    r = json.loads(line)
    p = r.get("payload") or {}
    if r.get("type") == "message" and p.get("role") == "system":
        print(p["text"])
PY
}
# The /settings page's Error retry row, then the page closed.
cd_setting() {
	local found
	submit "$S214" "/settings"
	wait_for 5 "$S214" -F "Changes apply at once" || fail "/settings never opened"
	type_text "$S214" "retry"
	found="$(wait_pane 5 "$S214" -E "Error retry +[0-9]")" || fail "/settings found no Error retry row"
	printf '%s\n' "$found"
	keys "$S214" Escape
	keys "$S214" Escape
	wait_for 5 "$S214" -E '^❯' || fail "Esc did not close /settings"
}
# The session is in $1, by the footer's workspace row: the screen and the
# conversation above it.
cd_in() { wait_pane 15 "$S214" -S -80 -- -E "^  ▸ $1( |$)"; }

# 1. Mid-turn. The pane outlives the app, for the exit hint.
launch -c "$CD_REPO" "$S214" 160 32 "$CD_ENV ALTER_ZERO_HISTORY_FILE=$CD_HISTORY ALTER_ZERO_STARTUP_DELAY_MS=1500 $BIN_ABS; echo CD_EXITED; sleep 60"
submit "$S214" "$USER_MSG"
wait_for 5 "$S214" -F "esc to interrupt" || fail "the turn never started"
submit "$S214" "/cd src"
cd_busy="$(wait_pane 5 "$S214" -F "/cd is disabled while a task is in progress")" || fail "/cd mid-turn did not say why it waits"
note "/cd while a turn runs"
printf '%s\n' "$cd_busy"
wait_summaries 20.1 "$S214" 1 -S -40 >/dev/null || fail "the turn never settled"
cd_recorded "the first turn"
cd_original="$CD_FILE"

# 2. The same draft, sent again: into the repository's src/.
keys "$S214" Enter
cd_src="$(cd_in "~/app/src")" || fail "/cd src never moved the session"
note "in the subdirectory"
printf '%s\n' "$cd_src"
cd_recorded "the conversation in src/"
cd_fork="$CD_FILE"
cd_src_retry="$(cd_setting)"

# 3. Nowhere to go.
submit "$S214" "/cd nope"
cd_nope="$(wait_pane 5 "$S214" -F "Can't change directory: no directory at ~/app/src/nope")" || fail "a missing directory was not refused in words"
note "a directory that isn't there"
printf '%s\n' "$cd_nope"
keys "$S214" C-u

# 4. Out of the repository. The directories up there are listed once they
#    are read, none of them marked; ↑ picks the last.
type_text "$S214" "/cd ../../"
cd_listed="$(wait_pane 5 "$S214" -F "(0/2)")" || fail "the directories under the path were never listed"
note "the directories under the path"
printf '%s\n' "$cd_listed"
keys "$S214" Up
wait_for 5 "$S214" -E "^→ My Site/ *$" || fail "Up did not pick the last directory"
keys "$S214" Enter
cd_site="$(cd_in "~/My Site")" || fail "Enter never went to the directory picked"
note "out of the repository"
printf '%s\n' "$cd_site"
cd_recorded "the conversation in My Site"
cd_away="$CD_FILE"
cd_site_retry="$(cd_setting)"
submit "$S214" "!pwd"
wait_for 5 "$S214" -F "⎿  $CD_SITE" || fail "a ! command does not run in the new directory"

# 5. And back, the next message typed ahead of the move.
keys "$S214" "/cd -" Enter "typed ahead"
cd_back="$(cd_in "~/app/src")" || fail "/cd - never went back"
cd_ahead="$(wait_pane 5 "$S214" -E "^❯ typed ahead *$")" || fail "what was typed right behind /cd did not go along"
note "back again"
printf '%s\n' "$cd_ahead"
keys "$S214" C-u
cd_recorded "the conversation back in src/"
cd_returned="$CD_FILE"
cd_back_retry="$(cd_setting)"
submit "$S214" "/cd ."
cd_same="$(wait_pane 5 "$S214" -F "Already in ~/app/src")" || fail "/cd . did not say the session is there already"
cd_same_files="$(cd_count)"

# 6. A quit.
submit "$S214" "/quit"
wait_for 5 "$S214" -F "CD_EXITED" || fail "the app did not exit on /quit"
cd_hint="$(tmux capture-pane -t "$S214" -p -J -S -20)"
note "the exit hint after a move"
printf '%s\n' "$cd_hint"

# 7. Before anything is said: home, from the palette.
S214H="${S}_cdhome"
launch -c "$CD_REPO" "$S214H" 100 24 "$CD_ENV ALTER_ZERO_HISTORY_FILE=/dev/null ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN_ABS --permission-mode auto"
type_text "$S214H" "/cd"
cd_row="$(wait_pane 5 "$S214H" -F "Change the working directory")" || fail "the palette never listed /cd"
keys "$S214H" Enter
cd_home="$(wait_pane 15 "$S214H" -E "Working directory changed to ~ *$")" || fail "a bare /cd never went home"
note "home, with nothing said yet"
printf '%s\n' "$cd_home"
type_text "$S214H" "/cd AP"
wait_for 5 "$S214H" -E "^  app/ *$" || fail "the directory begun was never listed"
keys "$S214H" Tab
cd_completed="$(wait_pane 5 "$S214H" -E "^❯ /cd app/ *$")" || fail "Tab did not complete the path"
wait_for 5 "$S214H" -E "^  src/ *$" || fail "the directory completed was never listed in turn"
keys "$S214H" Enter
cd_from_home="$(wait_pane 15 "$S214H" -E "^  ▸ ~/app( |$)")" || fail "Enter did not follow the completed path"
cd_home_files="$(cd_count)"

# Phase 214: /cd.
expect_has "$cd_busy" -E "^❯ /cd src$" "the refused command left the box"
expect_eq "$(cd_meta "$cd_original" cwd)" "$CD_REPO" "the original's meta moved"
expect_eq "$(cd_notes "$cd_original")" "" "the notice reached the original's file"
expect_file_lacks "$cd_original" -F "/cd src" "the command reached the conversation"
expect_has "$cd_src" -F "❯ $USER_MSG" "the conversation did not come along"
expect_has "$cd_src" -F "$EXPECT_REPLY" "the reply did not come along"
expect_eq "$(cd_meta "$cd_fork" cwd)" "$CD_REPO/src" "the copy's meta does not name the directory it moved to"
expect_ne "$(cd_meta "$cd_fork" forked_from)" "" "the copy does not name the conversation it continues"
expect_eq "$(cd_notes "$cd_fork")" "Working directory changed to $CD_REPO/src. Paths and command output above refer to the previous working directory, $CD_REPO." "the model's notice"
expect_has "$cd_src_retry" -E "Error retry +5" "the project's setting was lost within its repository"
expect_has "$cd_src" -E "^  ▸ ~/app/src .*⏵⏵ edit" "the permission mode changed within its repository"
expect_has "$cd_nope" -E "^❯ /cd nope$" "a path that failed left the box"
expect_has "$cd_listed" -E "^  app/ *$" "the band lists a directory with a mark, or not at all"
expect_has "$cd_listed" -E "^  My Site/ *$" "the band lacks the directory with a space in its name"
expect_lacks "$cd_listed" -F "◆" "the footer is still under the band"
expect_eq "$(cd_meta "$cd_away" cwd)" "$CD_SITE" "the conversation was not recorded in the directory with a space in its name"
expect_lacks "$cd_site_retry" -E "Error retry +5" "one project's setting followed the session into another"
expect_has "$cd_site" -E "^  ▸ ~/My Site .*⏵⏵ manual" "the conversation did not take up the stricter mode of the directory it moved to"
expect_file_has "$CD_HISTORY" -F "/cd ../../My Site/" "the command is not in the input history"
expect_eq "$(cd_meta "$cd_returned" cwd)" "$CD_REPO/src" "the conversation was not recorded back in src/"
expect_has "$cd_back_retry" -E "Error retry +5" "going back lost the project's setting"
expect_has "$cd_back" -E "^  ▸ ~/app/src .*⏵⏵ manual" "going back loosened the conversation's permission mode"
expect_lacks "$cd_same" -F "❯ /cd" "a move to where the session is left the command in the box"
expect_eq "$cd_same_files" "4" "a move to where the session is recorded a file"
expect_has "$cd_hint" -F "alter-zero -C $CD_REPO/src --resume $(cd_meta "$cd_returned" id)" "the exit hint does not start in the directory"
expect_has "$cd_row" -E "^→ /cd " "the palette does not highlight /cd"
expect_has "$cd_home" -E "^  ▸ ~( |$)" "the footer does not name the home directory"
expect_has "$cd_home" -E "^  ▸ ~ .*⏵⏵ auto" "the first move lost --permission-mode"
expect_has "$cd_from_home" -E "^  ▸ ~/app .*⏵⏵ auto" "the second move lost --permission-mode"
expect_eq "$cd_home_files" "4" "a move before anything was said recorded a file"
