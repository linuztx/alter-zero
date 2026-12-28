#!/usr/bin/env bash
# Phase 183 — /worktree continues in a new checkout, resumes back, removes it, and the exit hint names it
#
# `/worktree` (docs/sessions/worktree.md) moves the session into another
# checkout of the repository, on the same screen. In order:
#   1. after a turn, the menu names the checkout, the commit a new worktree
#      checks out, and the uncommitted change that stays behind;
#   2. Continue makes a detached checkout under the config home's
#      worktrees/, its post-checkout hook run with no terminal to reach,
#      lands in the same subdirectory, and carries the conversation on in a
#      file of its own: a fork whose meta names the new directory and the
#      original, and whose notice tells the model where it is now, where it
#      was, that the uncommitted change was not copied and to make a branch
#      before committing;
#   3. Browse opens on the main checkout, and its Resume brings the first
#      conversation back there, recording nothing new;
#   4. Browse then opens on the worktree, and Remove (Cancel first) removes
#      it, its bucket and git's record of it;
#   5. a second Continue, then a quit: the exit hint starts with -C, since the
#      shell is still where the app was launched;
#   6. outside a repository, a toast says why over a composer that stayed: no
#      page is drawn for the moment git takes, and what is typed right behind
#      the command is in the box. With a git slow to answer the page is there
#      to wait on, and closes again with the same toast;
#   7. with checkpoints on, a new worktree, whose pool is under the config
#      home, gets a checkpoint store of its own, not the state directory's
#      refusal;
#   8. with the config home and the conversations named relative to the
#      directory the run starts in, two switches leave both where they were:
#      the worktree keeps the setting, the second worktree joins the first in
#      the pool, its conversation is recorded with the others, and no second
#      state directory appears;
#   9. two Ctrl+C in one read while a checkout's hook runs: the first closes
#      the page, which stops the checkout, the second quits, and the app does
#      not exit before git is stopped and what it made is removed.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S183="${S}_worktree"
WT_REPO="$(work_dir app)"
git -C "$WT_REPO" init -q
git -C "$WT_REPO" config user.name "Smoke Test"
git -C "$WT_REPO" config user.email "smoke@example.invalid"
mkdir -p "$WT_REPO/src"
printf 'fn main() {}\n' >"$WT_REPO/src/main.rs"
printf 'committed\n' >"$WT_REPO/README.md"
git -C "$WT_REPO" add src/main.rs README.md
git -C "$WT_REPO" commit -qm "Initial worktree fixture"
git -C "$WT_REPO" branch -M main
printf 'not committed\n' >>"$WT_REPO/README.md"
# A post-checkout hook that reaches for the terminal, as a prompt would. git
# runs it while a worktree is made, detached from the app's terminal, so it
# must find none: one it found would draw over the screen and read the keys.
WT_TTY_LOG="$SMOKE_TMP/hook-tty.log"
cat >"$WT_REPO/.git/hooks/post-checkout" <<HOOK
#!/bin/sh
if (true </dev/tty) 2>/dev/null; then echo terminal; else echo none; fi >>'$WT_TTY_LOG'
HOOK
chmod +x "$WT_REPO/.git/hooks/post-checkout"
WT_REAL="$(cd "$WT_REPO" && pwd -P)"
WT_HEAD="$(git -C "$WT_REPO" rev-parse HEAD)"
WT_SHORT="${WT_HEAD:0:7}"
WT_ROOT="$SMOKE_CFG/worktrees"
# A knob this directory changed (docs/config/per-directory-state.md): the
# worktree session must keep it, as all per-directory state stays with the
# directory the run started in.
cat >"$SMOKE_CFG/settings.json" <<SETTINGS
{ "projects": { "$WT_REAL/src": { "error_retry": 5 } } }
SETTINGS
# …and a last mascot chosen anywhere, which a directory's first launch pins
# as its own: the worktree session must not pin one for the worktree.
printf '{ "mascot": "sprout" }\n' >"$SMOKE_CFG/mascot.json"

# What the page says outside a repository.
WT_NO_REPO="/worktree needs a git repository, and this directory is not in one"

# The rollout files recorded so far.
wt_rollouts() { find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | sort; }
# Exactly $1 rollout files exist.
wt_rollouts_are() { [ "$(wt_rollouts | wc -l | tr -d ' ')" = "$1" ]; }
# A rollout file's conversation id: its name after `rollout-{stamp}-`.
wt_id() {
	local name
	name="$(basename "$1" .jsonl)"
	printf '%s' "${name:28}"
}
# The managed checkouts, `<worktrees>/<bucket>/app`, resolved.
wt_checkouts() {
	local dir
	find "$WT_ROOT" -mindepth 2 -maxdepth 2 -type d -name app 2>/dev/null | sort | while read -r dir; do
		(cd "$dir" && pwd -P)
	done
}
# How many buckets `<worktrees>` holds.
wt_buckets() { find "$WT_ROOT" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l | tr -d ' '; }
# git's checkouts of the fixture, one path per line.
wt_listed() { git -C "$WT_REPO" worktree list --porcelain | sed -n 's/^worktree //p'; }
# A rollout's meta field ($2), or nothing.
wt_meta() {
	head -1 "$1" | python3 -c 'import json, sys; print(json.load(sys.stdin)["payload"].get(sys.argv[1], ""))' "$2"
}
# A rollout's system notes, one per line.
wt_notes() {
	python3 - "$1" <<'PY'
import json, sys
for line in open(sys.argv[1]):
    r = json.loads(line)
    p = r.get("payload") or {}
    if r.get("type") == "message" and p.get("role") == "system":
        print(p["text"])
PY
}
# Open the page from the palette and wait for its menu.
wt_open() {
	type_text "$S183" "/worktree"
	wait_for 5 "$S183" -F "Work in a separate git worktree" || fail "the palette never listed /worktree"
	keys "$S183" Enter
	wait_for 10 "$S183" -F "Browse worktrees" || fail "/worktree never showed its menu"
}
# The value of the /settings row a search for $1 finds, then the page closed.
wt_setting() {
	local found
	type_text "$S183" "/settings"
	wait_for 5 "$S183" -F "Open settings menu" || fail "the palette never listed /settings"
	keys "$S183" Enter
	wait_for 5 "$S183" -F "Changes apply at once" || fail "/settings never opened"
	type_text "$S183" "$1"
	found="$(wait_pane 5 "$S183" -E "Error retry +[0-9]")" || {
		dump "captured pane (/settings, searched for $1)" "$(pane "$S183")" >&2
		fail "/settings found no Error retry row"
	}
	printf '%s\n' "$found"
	keys "$S183" Escape
	keys "$S183" Escape
	wait_for 5 "$S183" -E '^❯' || fail "Esc did not close /settings"
}
# How many checkpoint stores snapshot a checkout in the pool: a store is
# named after its dashed directory (docs/sessions/checkpoint.md).
wt_pool_stores() {
	find "$SMOKE_CFG/checkpoints" -mindepth 1 -maxdepth 1 -type d -name '*-worktrees-*' 2>/dev/null | wc -l | tr -d ' '
}
wt_pool_stores_are() { [ "$(wt_pool_stores)" = "$1" ]; }
# The config home's own files that name $1.
wt_state_naming() { grep -lF "$1" "$SMOKE_CFG"/*.json 2>/dev/null | xargs -r -n1 basename; }
# Open the page's checkout list.
wt_browse() {
	wt_open
	keys "$S183" 3
	wait_for 5 "$S183" -F "enter open" || fail "Browse never listed the checkouts"
}

# The pane outlives the app, for the exit hint it prints after restore.
launch -c "$WT_REPO/src" "$S183" 160 32 "$APP_ABS; echo WT_EXITED; sleep 60"
submit "$S183" "$USER_MSG"
wait_summaries 20.1 "$S183" 1 -S -40 >/dev/null || fail "the first turn never settled"
poll 5 wt_rollouts_are 1 || fail "the first turn recorded no file"
wt_original="$(wt_rollouts | head -1)"

# 1. The menu.
wt_open
wt_menu="$(pane "$S183")"
note "the menu after a turn"
printf '%s\n' "$wt_menu"

# 2. Continue this conversation, in a new worktree.
keys "$S183" Enter
wt_landed="$(wait_pane 15 "$S183" -S -60 -- -F "Working directory changed to")" || fail "Continue never switched"
note "after Continue"
printf '%s\n' "$wt_landed"
poll 5 wt_rollouts_are 2 || fail "the continued conversation got no file of its own"
wt_fork="$(wt_rollouts | grep -vxF "$wt_original" | head -1)"
wt_checkout="$(wt_checkouts | head -1)"
wt_listed_after="$(wt_listed)"
wt_readme="$(cat "${wt_checkout:-/nonexistent}/README.md" 2>/dev/null)"
wt_detached="$(git -C "${wt_checkout:-/nonexistent}" symbolic-ref -q HEAD || echo detached)"
wt_at="$(git -C "${wt_checkout:-/nonexistent}" rev-parse HEAD 2>/dev/null)"
wt_retry="$(wt_setting retry)"
note "the worktree's Error retry row"
printf '%s\n' "$wt_retry"
# The /resume picker's density is per-directory state too: opening the
# picker pins the last choice for the directory, and Ctrl+O saves the new
# one, both for the directory the run started in.
submit "$S183" "/resume"
wait_for 5 "$S183" -F "Type to search" || fail "/resume never opened in the worktree"
keys "$S183" C-o
keys "$S183" Escape
wait_for 5 "$S183" -E '^❯' || fail "Esc did not close /resume"
wt_state_files="$(wt_state_naming "${wt_checkout:-/nonexistent}")"
wt_density_kept="$(grep -cF "\"$WT_REAL/src\"" "$SMOKE_CFG/resume.json" 2>/dev/null)"

# 3. Browse: the main checkout first, its Resume brings the first
#    conversation back.
wt_browse
wt_list="$(pane "$S183")"
note "the checkouts, from the worktree"
printf '%s\n' "$wt_list"
keys "$S183" Enter
wait_for 5 "$S183" -F "Copy its path" || fail "Enter on the main checkout opened no actions"
wt_main_actions="$(pane "$S183")"
note "the main checkout's actions"
printf '%s\n' "$wt_main_actions"
keys "$S183" 2
wt_back="$(wait_pane 15 "$S183" -S -60 -- -F "~/app/src")" || fail "Resume never brought the session back to the main checkout"
note "resumed in the main checkout"
printf '%s\n' "$wt_back"
wt_files_back="$(wt_rollouts | wc -l | tr -d ' ')"

# 4. Browse: now on the worktree; Remove it.
wt_browse
keys "$S183" Enter
wait_for 5 "$S183" -F "Remove this worktree" || fail "Enter on the worktree opened no actions"
wt_worktree_actions="$(pane "$S183")"
note "the worktree's actions, from the main checkout"
printf '%s\n' "$wt_worktree_actions"
keys "$S183" 5
wt_confirm="$(wait_pane 5 "$S183" -F "Remove this worktree?")" || fail "Remove did not ask first"
note "the removal's question"
printf '%s\n' "$wt_confirm"
keys "$S183" 2
wt_removed="$(wait_pane 15 "$S183" -F "The one checkout of this repository")" || fail "the removed worktree never left the list"
note "after the removal"
printf '%s\n' "$wt_removed"
wt_buckets_after="$(wt_buckets)"
wt_listed_removed="$(wt_listed | wc -l | tr -d ' ')"
keys "$S183" Escape
wait_for 5 "$S183" -F "Browse worktrees" || fail "Esc did not step back to the menu"
keys "$S183" Escape
wait_for 5 "$S183" -E '^❯' || fail "Esc did not close the page"

# 5. A second Continue, then a quit.
wt_open
keys "$S183" Enter
wait_pane 15 "$S183" -S -60 -- -F "Working directory changed to" >/dev/null || fail "the second Continue never switched"
poll 5 wt_rollouts_are 3 || fail "the second continued conversation got no file of its own"
wt_second="$(wt_checkouts | head -1)"
submit "$S183" "/quit"
wait_for 5 "$S183" -F "WT_EXITED" || fail "the app did not exit on /quit"
wt_hint="$(tmux capture-pane -t "$S183" -p -J -S -20)"
note "the exit hint after a switch"
printf '%s\n' "$wt_hint"
wt_hint_id="$(printf '%s\n' "$wt_hint" | sed -n 's/.*--resume \([a-f0-9-]*\).*/\1/p' | tail -1)"
tmux kill-session -t "$S183" 2>/dev/null

# 6. Outside a repository: a toast says why, and no page flashes on the way
#    to it. The bytes are recorded, since a frame that short is over before a
#    capture sees it.
S183P="${S}_worktreeplain"
WT_PLAIN="$(work_dir plain)"
WT_PLAIN_RAW="$SMOKE_TMP/plain.raw"
launch -c "$WT_PLAIN" "$S183P" 160 24 "$APP_ABS"
type_text "$S183P" "/worktree"
wait_for 5 "$S183P" -F "Work in a separate git worktree" || fail "the palette never listed /worktree outside a repository"
tmux pipe-pane -t "$S183P" -o "cat > '$WT_PLAIN_RAW'"
# One send, so the text is behind the command before git can answer.
keys "$S183P" Enter h e l l o
wait_for 10 "$S183P" -F "$WT_NO_REPO" || fail "/worktree outside a repository did not say why"
wt_plain="$(wait_pane 5 "$S183P" -E '^❯ hello *$')" || fail "what was typed right behind /worktree never reached the box"
tmux pipe-pane -t "$S183P"
note "/worktree outside a repository"
printf '%s\n' "$wt_plain"
tmux kill-session -t "$S183P" 2>/dev/null

#    …and with a git that takes a second over its answer.
S183W="${S}_worktreewait"
WT_SLOW_BIN="$SMOKE_TMP/slowbin"
mkdir -p "$WT_SLOW_BIN"
printf '#!/bin/sh\nsleep 1.5\nexec "%s" "$@"\n' "$(command -v git)" >"$WT_SLOW_BIN/git"
chmod +x "$WT_SLOW_BIN/git"
launch -c "$WT_PLAIN" "$S183W" 160 24 "env PATH='$WT_SLOW_BIN:$PATH' $APP_ABS"
type_text "$S183W" "/worktree"
wait_for 5 "$S183W" -F "Work in a separate git worktree" || fail "the palette never listed /worktree with a slow git"
keys "$S183W" Enter
wt_waited="$(wait_pane 10 "$S183W" -F "Reading the repository…")" || fail "a git slow to answer got no page"
note "/worktree waiting on a slow git"
printf '%s\n' "$wt_waited"
wait_for 10 "$S183W" -F "$WT_NO_REPO" || fail "/worktree with a slow git did not say why"
wt_waited_after="$(pane "$S183W")"
tmux kill-session -t "$S183W" 2>/dev/null

# 7. Checkpoints on (the suite turns them off): a new conversation in a new
#    worktree, whose checkout is under the config home.
S183C="${S}_worktreecheckpoints"
launch -c "$WT_REPO/src" "$S183C" 160 32 "env $CFG_ENV_NOHIST ALTER_ZERO_CHECKPOINTS=1 ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN_ABS"
S183_FIRST="$S183"
S183="$S183C"
wt_open
keys "$S183" 2
wt_checkpointed="$(wait_pane 15 "$S183" -F "Working directory changed to")" || fail "the session never moved with checkpoints on"
note "a new conversation in a new worktree, checkpoints on"
printf '%s\n' "$wt_checkpointed"
poll 10 wt_pool_stores_are 1
wt_stores="$(wt_pool_stores)"
S183="$S183_FIRST"
tmux kill-session -t "$S183C" 2>/dev/null

# 8. The config home and the conversations named relative to the directory
#    the run starts in: a switch moves the working directory, and they must
#    stay where they were rather than be read again in the new checkout. The
#    pool is the config home's, so a worktree made from the first one goes
#    beside it.
S183R="${S}_worktreerelative"
WT_REL_CFG="$SMOKE_HOME/relcfg"
WT_REL_SESSIONS="$SMOKE_HOME/relsessions"
mkdir -p "$WT_REL_CFG"
cat >"$WT_REL_CFG/settings.json" <<SETTINGS
{ "projects": { "$WT_REAL/src": { "error_retry": 5 } } }
SETTINGS
# The checkouts in that pool, and the conversations recorded beside it.
wt_rel_pool() { find "$WT_REL_CFG/worktrees" -mindepth 2 -maxdepth 2 -type d -name app 2>/dev/null | wc -l | tr -d ' '; }
wt_rel_pool_is() { [ "$(wt_rel_pool)" = "$1" ]; }
wt_rel_recorded() { find "$WT_REL_SESSIONS" -type f -name 'rollout-*.jsonl' 2>/dev/null | wc -l | tr -d ' '; }
wt_rel_recorded_is() { [ "$(wt_rel_recorded)" = "$1" ]; }
# The bucket of the checkout the screen last said the session moved to:
# the last `worktrees/<bucket>/` of that path, wherever the pool is.
wt_rel_landed() {
	pane "$S183" | sed -n 's|.*Working directory changed to .*worktrees/\([0-9a-f]*\)/.*|\1|p' | tail -1
}
# The session moved to a checkout other than the first, and is ready for
# text: until it is, what is typed goes to the page that makes the checkout.
wt_rel_moved_on() {
	local bucket
	bucket="$(wt_rel_landed)"
	[ -n "$bucket" ] && [ "$bucket" != "$wt_rel_first" ] && pane_has "$S183" -E '^❯'
}
launch -c "$WT_REPO/src" "$S183R" 160 32 "env $CFG_ENV_NOHIST ALTER_ZERO_CONFIG_DIR=../../relcfg ALTER_ZERO_SESSIONS_DIR=../../relsessions ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN_ABS"
S183="$S183R"
wt_open
keys "$S183" 2
wait_pane 15 "$S183" -F "Working directory changed to" >/dev/null || fail "the session never moved with relative state directories"
wt_rel_first="$(wt_rel_landed)"
wt_rel_retry="$(wt_setting retry)"
wt_open
keys "$S183" 2
poll 15 wt_rel_moved_on || fail "the session never moved to a second worktree"
wt_rel_checkouts="$(wt_rel_pool)"
submit "$S183" "$USER_MSG"
poll 20 wt_rel_recorded_is 1
wt_rel_files="$(wt_rel_recorded)"
wt_rel_dirs="$(find "$SMOKE_HOME" -type d \( -name relcfg -o -name relsessions \) | sort)"
note "state directories named relative to the starting directory, after two switches"
printf '%s\n' "$wt_rel_dirs"
S183="$S183_FIRST"
tmux kill-session -t "$S183R" 2>/dev/null

# 9. A quit right behind a stopped creation. git runs detached and outlives
#    the app, so unless the app stops it and removes what it made before
#    exiting, nothing will: the checkout finishes once its hook does, a
#    worktree no session asked for.
S183Q="${S}_worktreequit"
WT_SLOW="$(work_dir slow)"
WT_SLOW_POOL="$SMOKE_HOME/slowpool"
WT_SLOW_LOG="$SMOKE_TMP/slow-hook.log"
git -C "$WT_SLOW" init -q
git -C "$WT_SLOW" -c user.name="Smoke Test" -c user.email=smoke@example.invalid commit -q --allow-empty -m "Slow worktree fixture"
cat >"$WT_SLOW/.git/hooks/post-checkout" <<HOOK
#!/bin/sh
echo started >>'$WT_SLOW_LOG'
sleep 5
echo finished >>'$WT_SLOW_LOG'
HOOK
chmod +x "$WT_SLOW/.git/hooks/post-checkout"
# The hook has begun: git has checked the files out and recorded the
# worktree.
wt_slow_started() { grep -qx started "$WT_SLOW_LOG" 2>/dev/null; }
launch -c "$WT_SLOW" "$S183Q" 160 32 "env $CFG_ENV_NOHIST ALTER_ZERO_WORKTREES_DIR=$WT_SLOW_POOL ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN_ABS; echo WT_QUIT_EXITED; sleep 60"
S183="$S183Q"
wt_open
keys "$S183" 2
poll 10 wt_slow_started || fail "the slow checkout's hook never started"
# One send, so both arrive in one read, as a quick double press does.
keys "$S183" C-c C-c
wait_for 10 "$S183" -F "WT_QUIT_EXITED" || fail "two Ctrl+C did not quit while a worktree was being made"
wt_quit_left="$(find "$WT_SLOW_POOL" -mindepth 1 -maxdepth 2 2>/dev/null)"
wt_quit_listed="$(git -C "$WT_SLOW" worktree list --porcelain | grep -c '^worktree ')"
note "the pool and git's worktrees as the app exits, a creation stopped"
printf 'pool: %s\nworktrees: %s\n' "${wt_quit_left:-empty}" "$wt_quit_listed"
S183="$S183_FIRST"
tmux kill-session -t "$S183Q" 2>/dev/null

# Phase 183: /worktree.
expect_has "$wt_menu" -F "~/app · main at $WT_SHORT" "the menu does not name the checkout, its branch and HEAD"
expect_has "$wt_menu" -F "A new worktree checks out $WT_SHORT with a detached HEAD." "the menu does not say what a new worktree checks out"
expect_has "$wt_menu" -F "(1 file)" "the menu does not count the uncommitted change that stays"
expect_has "$wt_menu" -E "❯ 1\. Continue this conversation" "Continue is not highlighted after a turn"
expect_ne "${wt_checkout:-}" "" "Continue made no checkout under $WT_ROOT"
expect_eq "$(printf '%s\n' "$wt_listed_after" | tail -1)" "${wt_checkout:-}" "git does not list the new checkout"
expect_eq "$wt_detached" "detached" "the new checkout is on a branch"
expect_eq "$wt_at" "$WT_HEAD" "the new checkout is not at HEAD"
expect_eq "$wt_readme" "committed" "the uncommitted change was copied into the new checkout"
expect_eq "$(head -1 "$WT_TTY_LOG" 2>/dev/null)" "none" "the post-checkout hook reached the app's terminal"
expect_has "$wt_retry" -E "Error retry +5" "the worktree session lost the starting directory's settings"
expect_eq "$wt_state_files" "" "the switch wrote per-directory state for the worktree"
expect_eq "$wt_density_kept" "1" "the /resume density was not kept for the starting directory"
expect_has "$wt_landed" -F "❯ $USER_MSG" "the conversation did not carry into the worktree"
expect_has "$wt_landed" -F "$EXPECT_REPLY" "the reply did not carry into the worktree"
expect_eq "$(wt_meta "${wt_fork:-/nonexistent}" cwd)" "${wt_checkout:-}/src" "the fork's meta does not name the subdirectory it landed in"
expect_eq "$(wt_meta "${wt_fork:-/nonexistent}" forked_from)" "$(wt_id "$wt_original")" "the fork's meta does not name the conversation it continues"
expect_eq "$(wt_meta "$wt_original" cwd)" "$WT_REAL/src" "the original's meta moved"
expect_file_has "${wt_fork:-/nonexistent}" -F "\"text\":\"$USER_MSG\"" "the fork's file lacks the conversation"
expect_eq "$(wt_notes "${wt_fork:-/nonexistent}")" "Working directory changed to ${wt_checkout:-}/src: a new worktree of this repository at $WT_SHORT (detached HEAD). Changes not committed in $WT_REAL were not copied. Paths and command output above refer to the previous working directory, $WT_REAL/src. Create a branch (git switch -c <name>) before committing work you want to keep." "the model's notice"
expect_file_lacks "$wt_original" -F "Working directory changed to" "the notice reached the original's file"
expect_has "$wt_list" -F "The 2 checkouts of this repository, the main one first." "Browse does not count the checkouts"
expect_has "$wt_list" -E "❯ ~/app +main · 1 changed" "Browse does not open on the main checkout, with its change"
expect_has "$wt_list" -F "detached at $WT_SHORT · this checkout" "Browse does not mark the worktree as this checkout"
expect_has "$wt_main_actions" -F "Resume its latest conversation" "the main checkout offers no Resume"
expect_has "$wt_main_actions" -F "Remove this worktree  (it holds the repository)" "the main checkout's Remove is not dimmed"
expect_has "$wt_back" -F "❯ $USER_MSG" "the resumed conversation is not on screen"
expect_lacks "$wt_back" -F "Working directory changed to" "the worktree's notice is still on screen after the resume"
expect_eq "$wt_files_back" "2" "resuming recorded a file"
expect_has "$wt_worktree_actions" -E "❯ 1\. Continue this conversation there" "the worktree's actions do not open on Continue"
expect_has "$wt_confirm" -F "Its ignored files, such as build output and .env files, go with it." "the removal does not warn about ignored files"
expect_has "$wt_confirm" -E "❯ 1\. Cancel" "Cancel is not the removal's default"
expect_eq "$wt_buckets_after" "0" "the removed worktree's bucket is still there"
expect_eq "$wt_listed_removed" "1" "git still lists the removed worktree"
expect_ne "${wt_second:-}" "" "the second Continue made no checkout"
expect_has "$wt_hint" -F "Resume this session with:" "the quit printed no exit hint"
expect_has "$wt_hint" -F "alter-zero -C ${wt_second:-/nonexistent}/src --resume $wt_hint_id" "the exit hint does not start in the worktree"
expect_ne "$wt_hint_id" "" "the exit hint names no session"
expect_eq "$(wt_rollouts | grep -c -- "-$wt_hint_id.jsonl")" "1" "the exit hint's id names no rollout file"
expect_lacks "$wt_plain" -F "Browse worktrees" "a page stayed open outside a repository"
expect_file_lacks "$WT_PLAIN_RAW" -F "Reading the repository" "the page flashed outside a repository"
expect_file_has "$WT_PLAIN_RAW" -F "needs a git repository" "the recording missed the toast"
expect_has "$wt_waited" -F "esc close" "the page that waits names no key"
expect_lacks "$wt_waited_after" -F "Reading the repository" "the page stayed open once a slow git answered"
expect_eq "$wt_stores" "1" "a checkout in the pool got no checkpoint store of its own"
expect_has "$wt_rel_retry" -E "Error retry +5" "a relative ALTER_ZERO_CONFIG_DIR was read again in the worktree"
expect_eq "$wt_rel_checkouts" "2" "a worktree made from a worktree went to a pool read again there"
expect_eq "$wt_rel_files" "1" "the worktree's conversation was not recorded where the run's conversations are"
expect_eq "$wt_rel_dirs" "$WT_REL_CFG"$'\n'"$WT_REL_SESSIONS" "a switch made a second state directory"
expect_eq "$wt_quit_left" "" "a quit as a creation was stopped left its checkout in the pool"
expect_eq "$wt_quit_listed" "1" "a quit as a creation was stopped left git recording the worktree"
