#!/usr/bin/env bash
# Phase 42 — BACKGROUND SHELLS

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# BACKGROUND SHELLS (docs/tools/background.md). A long `!` command is
# moved to the background with Ctrl+B: its cell resolves to the fixed
# `⎿ Running in the background (↓ to manage)` row, the footer counts
# `· 1 shell`, ↓ LIGHTS THAT COUNT on cyan (the rest of the footer intact, no
# band yet) and Enter opens the manager band (the list page, its runtime
# ticking, then Enter opens the details page whose output box tails the
# STILL-STREAMING live output), a paste over either page goes nowhere,
# `x` stops the shell — committing the red `was stopped by the user` notice —
# and the page SETTLES where it is: `✘ Stopped after`, the output it had, no
# more `x to stop`. ← goes to the page of the finished shells, which says the
# same of it, and ← again to the list, which runs none and keeps them behind
# its last row. Once the manager is closed there is no way back in, since
# nothing runs: the footer counts nothing, ↓ lights nothing and Enter opens
# nothing (docs/tools/background.md *Finished shells*).
S42="${S}_background"
# A short command line (the notice headline must fit one row at 80 cols), with
# the slow streamer in a script file.
BG_SCRIPT="$SMOKE_TMP/bg.sh" # at the tree root: the headline must still fit one row
cat >"$BG_SCRIPT" <<'EOS'
i=0
while [ $i -lt 400 ]; do
	echo bgline$i
	i=$((i + 1))
	sleep 0.05
done
EOS
# In a short `~/work` cwd: this phase asserts the footer TAIL (`· 1 shell`),
# which the cwd pushes rightward off an 80-column row in a deep checkout.
launch -c "$(work_dir)" "$S42" 80 24 "$APP_ABS"
submit "$S42" "!sh $BG_SCRIPT"
# The hint is DELAYED (TOOL_BACKGROUND_HINT_DELAY, 3s): early in the run the
# command is clearly executing (its `⎿ Running…` row shows) but the Ctrl+B hint
# must NOT be there yet — a command that finishes right away never flashes it.
sleep 0.6
bg_early_pane="$(tmux capture-pane -t "$S42" -p)"
echo "==== Phase 42: early in the run — Running… but no Ctrl+B hint yet ===="
printf '%s\n' "$bg_early_pane"
# The running `!` cell shows the delayed Ctrl+B hint on its Running row. A
# separate row moved the composer for a tick when a command like `sleep 3`
# reached the hint delay just before it resolved.
bg_hint_pane="$(wait_pane 8 "$S42" -F "(ctrl+b to run in background)")"
echo "==== Phase 42: running ! command with the Ctrl+B hint ===="
printf '%s\n' "$bg_hint_pane"
# Ctrl+B: the runner hands the child to the registry; the cell resolves to the
# fixed backgrounded row and the footer gains the shell count.
tmux send-keys -t "$S42" C-b
bg_cell_pane=""
for _ in $(seq 1 30); do
	bg_cell_pane="$(tmux capture-pane -t "$S42" -p)"
	if printf '%s' "$bg_cell_pane" | grep -qF "Running in the background (↓ to manage)" \
		&& printf '%s' "$bg_cell_pane" | grep -qF "· 1 shell"; then
		break
	fi
	sleep 0.1
done
echo "==== Phase 42: cell resolved backgrounded + footer count ===="
printf '%s\n' "$bg_cell_pane"
# ↓ from the empty composer FOCUSES the footer's shell count first — it lights
# up on the default theme's accent — Catppuccin Mocha's sky, `#89DCEB`,
# SGR `48;2;137;220;235`, captured with -e (docs/rendering/theme.md; `ui/palette.rs`) — while the
# model/cwd segments stay put and no band opens. Enter is what opens it.
tmux send-keys -t "$S42" Down
sleep 0.3
bg_focus_pane="$(tmux capture-pane -t "$S42" -p)"
bg_focus_ansi="$(tmux capture-pane -t "$S42" -p -e)"
echo "==== Phase 42: ↓ lights the footer's shell indicator (no band yet) ===="
printf '%s\n' "$bg_focus_pane"
# Enter steps into the manager band on the list page.
tmux send-keys -t "$S42" Enter
bg_list_pane="$(wait_pane 5 "$S42" -F "Enter to view")"
echo "==== Phase 42: the ↓ manager list ===="
printf '%s\n' "$bg_list_pane"
# The row's runtime ticks with no key pressed and no output on the page.
bg_row="$(printf '%s\n' "$bg_list_pane" | grep -F "❯ sh ")"
bg_ticked() {
	local row
	row="$(tmux capture-pane -t "$S42" -p | grep -F "❯ sh ")"
	[ -n "$row" ] && [ "$row" != "$bg_row" ]
}
poll 5 bg_ticked || fail "the list's runtime never moved (stuck at '$bg_row')"
# A paste has no field to land in on either page; the hidden draft is checked
# once the band has closed.
tmux set-buffer -- "pasted over the list"
tmux paste-buffer -p -t "$S42"
# Enter opens the details page; its output box tails the live output.
tmux send-keys -t "$S42" Enter
bg_details_pane=""
for _ in $(seq 1 30); do
	bg_details_pane="$(tmux capture-pane -t "$S42" -p)"
	if printf '%s' "$bg_details_pane" | grep -qF "Shell details" \
		&& printf '%s' "$bg_details_pane" | grep -qF "bgline"; then
		break
	fi
	sleep 0.1
done
echo "==== Phase 42: the details page with live output ===="
printf '%s\n' "$bg_details_pane"
# The box follows the stream: the newest visible line number keeps advancing.
bg_seq_before="$(printf '%s\n' "$bg_details_pane" | grep -oE 'bgline[0-9]+' | tail -1)"
bg_seq_after="$bg_seq_before"
for _ in $(seq 1 30); do
	bg_details_later="$(tmux capture-pane -t "$S42" -p)"
	bg_seq_after="$(printf '%s\n' "$bg_details_later" | grep -oE 'bgline[0-9]+' | tail -1)"
	if [ -n "$bg_seq_after" ] && [ "$bg_seq_after" != "$bg_seq_before" ]; then
		break
	fi
	sleep 0.2
done
tmux set-buffer -- "pasted over the details"
tmux paste-buffer -p -t "$S42"
# `x` stops the shell: the red stopped notice commits and the page says how
# the shell ended, over the output it had.
tmux send-keys -t "$S42" x
bg_ended_pane="$(wait_pane 5 "$S42" -F "✘ Stopped after ")"
echo "==== Phase 42: the details page settled in place ===="
printf '%s\n' "$bg_ended_pane"
wait_for 5 "$S42" -S -40 -- -F "was stopped by the user" \
	|| fail "stopping the shell committed no notice"
# A second `x` finds nothing to stop, and ← goes to the page that has the shell
# now, then to the list.
tmux send-keys -t "$S42" x
tmux send-keys -t "$S42" Left
bg_finished_pane="$(wait_pane 5 "$S42" -F "1 shell finished")"
echo "==== Phase 42: the finished shells' page ===="
printf '%s\n' "$bg_finished_pane"
tmux send-keys -t "$S42" Left
bg_none_pane="$(wait_pane 5 "$S42" -F "None running")"
echo "==== Phase 42: the list with nothing running ===="
printf '%s\n' "$bg_none_pane"
tmux send-keys -t "$S42" Escape
bg_closed_pane="$(wait_pane 5 "$S42" -E "$FOOTER_RE")"
echo "==== Phase 42: closed, the footer counting nothing ===="
printf '%s\n' "$bg_closed_pane"
# ↓ has no count to light, so Enter opens nothing and the letter after them
# reaches the draft, which the band would have kept from it.
tmux send-keys -t "$S42" Down
tmux send-keys -t "$S42" Enter
tmux send-keys -t "$S42" z
bg_shut_pane="$(wait_pane 5 "$S42" -E '^❯ z$')"
echo "==== Phase 42: nothing running, no way back in ===="
printf '%s\n' "$bg_shut_pane"
tmux kill-session -t "$S42" 2>/dev/null

expect_lacks "$bg_early_pane" -F "(ctrl+b to run in background)" "the Ctrl+B hint showed immediately (it must wait a few seconds so a fast command never flashes it)"
expect_has "$bg_early_pane" -F "Running…" "the ! command was not visibly running early in its run (can't trust the no-hint check)"
expect_has "$bg_hint_pane" -E 'Running… .*\(ctrl\+b to run in background\)' "the Ctrl+B hint did not share the Running… row"
bg_early_prompt="$(printf '%s\n' "$bg_early_pane" | grep -nE '^❯' | tail -1 | cut -d: -f1)"
bg_hint_prompt="$(printf '%s\n' "$bg_hint_pane" | grep -nE '^❯' | tail -1 | cut -d: -f1)"
[ -n "$bg_early_prompt" ] || fail "no composer before the Ctrl+B hint"
expect_eq "$bg_hint_prompt" "$bg_early_prompt" "showing the delayed Ctrl+B hint moved the composer"
expect_has "$bg_cell_pane" -F "Running in the background (↓ to manage)" "Ctrl+B did not resolve the cell as backgrounded"
expect_has "$bg_cell_pane" -F "· 1 shell" "the footer never counted the running background shell"
# ↓ must FOCUS the footer's count, not open the band: the whole model row
# survives (model · 1 shell), the count is painted on the cyan background,
# and the manager's list is nowhere on screen yet.
expect_has "$bg_focus_pane" -E '^  ◆ dummy_model_name · 1 shell' "↓ did not keep the whole model row (model · 1 shell) while highlighting the indicator"
expect_lacks "$bg_focus_pane" -F "Background shells" "↓ opened the manager band outright (it must light the footer indicator and wait for Enter)"
expect_has "$bg_focus_ansi" '48;2;137;220;235' "the focused shell indicator is not painted on the cyan background"
for expect in "Background shells" "1 running" "Earlier in this session (0)" "Started by you" \
	"Enter to view · x to stop · Esc to close"; do
	expect_has "$bg_list_pane" -F "$expect" "Enter on the lit indicator did not open the manager list (no '$expect')"
done
expect_has "$bg_row" -E '  ❯ sh .*bg\.sh   [0-9]+s' "the list's row does not say what runs and for how long"
# The Ctrl+B hint had waited three seconds before the command was moved.
expect_lacks "$bg_row" -E '   [0-2]s' "the list counts from the move to the background, not from the command's start"
for expect in "Shell details" "Running for " " · started by you" "sh $BG_SCRIPT" \
	"╭─ Output ─" " last 10 lines ─╮" "x to stop · ← to go back · Esc to close"; do
	expect_has "$bg_details_pane" -F "$expect" "the details page is missing '$expect'"
done
if [ -z "$bg_seq_after" ] || [ "$bg_seq_after" = "$bg_seq_before" ]; then
	fail "the details output box did not stream (stuck at ${bg_seq_before:-nothing})"
fi
for expect in "Shell details" " · started by you" "sh $BG_SCRIPT" "bgline" "← to go back · Esc to close"; do
	expect_has "$bg_ended_pane" -F "$expect" "the settled details page is missing '$expect'"
done
expect_lacks "$bg_ended_pane" -F "x to stop" "a finished shell's page still offers to stop it"
for expect in "Earlier in this session" "Enter to view · ← to go back · Esc to close"; do
	expect_has "$bg_finished_pane" -F "$expect" "← from a finished shell did not go to their page (no '$expect')"
done
expect_has "$bg_finished_pane" -E '  ❯ sh .*bg\.sh   [0-9]+s +✘ stopped' "their page does not say how the shell ended"
expect_has "$bg_none_pane" -F "❯ Earlier in this session (1)" "← did not go back to the row that opens their page"
expect_has "$bg_none_pane" -E '    Last: sh .*bg\.sh · stopped · ' "the list does not say how the last shell ended"
expect_lacks "$bg_none_pane" -F "x to stop" "the list offers to stop a shell with none running"
for gone in "Shell details" "Background shells" "Earlier in this session"; do
	expect_lacks "$bg_closed_pane" -F "$gone" "Esc left the manager band open"
done
expect_lacks "$bg_closed_pane" -F "pasted over the" "a paste over the manager landed in the draft hidden under it"
expect_lacks "$(printf '%s\n' "$bg_closed_pane" | grep -E "$FOOTER_RE")" -F "shell" \
	"the footer still counts a shell with none running"
expect_has "$bg_shut_pane" -E '^❯ z$' "↓ and Enter did not leave the composer alone with none running"
expect_lacks "$bg_shut_pane" -F "Earlier in this session" "↓ and Enter opened the list with none running"
expect_has "$bg_closed_pane" -E "$FOOTER_RE" "the composer/footer did not come back after the band closed"
