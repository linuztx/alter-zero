#!/usr/bin/env bash
# Phase 192 — the two-row footer: the context gauge's bar, and the branch
#
# The session footer is two rows (docs/screen/footer.md): the model row, the
# context gauge pinned at its right edge — a bar of how full the window is,
# the counts and the whole percent — over the workspace row, the cwd and the
# git branch checked out there, the permission mode pinned under the gauge.
# In order:
#   1. at startup, in a checkout on `main`, under a forced window: right under
#      the box's bottom rule the model row leads with `◆` and ends on a hollow
#      bar and `0/100k (0%)`, and the workspace row under it reads
#      `▸ ~/repo ⎇ main` with the mode last;
#   2. a `!git checkout -b` moves the branch, and the row follows as the
#      command settles;
#   3. a HEAD detached behind the app's back — another terminal — shows from
#      the next turn: no branch and no dangling mark, while that turn's
#      context fills the bar's first cell;
#   4. a narrow checkout keeps both ends of the path and branch, and a
#      resize restores both names in full.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S192="${S}_footerrows"
# A checkout of the phase's own under its HOME, so the row reads `~/repo`. The
# app reads the branch from `.git/HEAD`, so an unborn branch is enough.
W192="$(work_dir repo)"
git -C "$W192" init -q
git -C "$W192" symbolic-ref HEAD refs/heads/main
F192_MODEL='^  ◆ dummy_model_name +▱▱▱▱▱▱▱▱ 0/100k \(0%\)$'

launch -c "$W192" "$S192" 100 24 "env ALTER_ZERO_CONTEXT_WINDOW=100000 $APP_ABS"

# 1. The two rows at startup.
f192_start="$(wait_pane 5 "$S192" -E "$F192_MODEL")" || fail "the model row never showed the hollow gauge"
dump "the footer at startup" "$f192_start"
expect_has "$f192_start" -E "$F192_MODEL" "the model row does not end on the gauge's bar, counts and whole percent"
expect_has "$f192_start" -E '^  ▸ ~/repo ⎇ main +⏵⏵ manual$' "the workspace row does not read '~/repo ⎇ main' with the mode last, behind its ⏵⏵"
f192_model_at="$(printf '%s\n' "$f192_start" | grep -nE "$F192_MODEL" | tail -1 | cut -d: -f1)"
expect_eq "$(printf '%s\n' "$f192_start" | sed -n "$((f192_model_at - 1))p" | grep -cE '^(─)+$')" 1 "the box's bottom rule is not right above the model row"
expect_eq "$(printf '%s\n' "$f192_start" | sed -n "$((f192_model_at + 1))p" | grep -cE '^  ▸ ~/repo ⎇ main +⏵⏵ manual$')" 1 "the workspace row is not right under the model row"

# 2. A `!` command moves the branch; the row follows as it settles.
submit "$S192" "!git checkout -b feat/smoke-192"
f192_moved="$(wait_pane 10 "$S192" -E '^  ▸ ~/repo ⎇ feat/smoke-192 +⏵⏵ manual$')" ||
	fail "the workspace row did not follow the branch the ! command checked out"
dump "after !git checkout -b" "$f192_moved"
expect_lacks "$f192_moved" -E '⎇ main' "the old branch is still named"

# 3. Detached behind the app's back: the next turn drops the mark.
printf '%s\n' "8d2f0c4e9a1b7c3d5e6f708192a3b4c5d6e7f809" >"$W192/.git/HEAD"
submit "$S192" "$USER_MSG"
f192_detached="$(wait_summaries 20 "$S192" 1)" || fail "the turn never settled"
dump "after a turn on a detached HEAD" "$f192_detached"
expect_has "$f192_detached" -E '^  ▸ ~/repo +⏵⏵ manual$' "a detached HEAD still shows a branch, or a dangling mark"
expect_lacks "$f192_detached" -F "⎇" "the mark stayed with no branch after it"
expect_has "$f192_detached" -E '^  ◆ dummy_model_name +▰▱▱▱▱▱▱▱ [0-9.]+k?/100k \((<1|[0-9]+)%\)$' "the turn's context did not fill the gauge's first cell"

# 4. The mode leaves 14 columns per name at this width.
S192="${S}_narrow"
W192="$(work_dir projects/rust/alter-zero)"
git -C "$W192" init -q
git -C "$W192" symbolic-ref HEAD refs/heads/feat/two-row-footer
launch -c "$W192" "$S192" 46 24 "$APP_ABS"
f192_narrow="$(wait_pane 5 "$S192" -E '^  ▸ ~/…/alter-zero ⎇ feat/t…-footer  ⏵⏵ manual$')" ||
	fail "a narrow footer lost the directory name, branch ends or permission mode"
dump "the narrow workspace row" "$f192_narrow"
tmux resize-window -t "$S192" -x 100 -y 24
f192_wide="$(wait_pane 5 "$S192" -E '^  ▸ ~/projects/rust/alter-zero ⎇ feat/two-row-footer +⏵⏵ manual$')" ||
	fail "the wider footer did not restore both names"
dump "the workspace row after widening" "$f192_wide"
