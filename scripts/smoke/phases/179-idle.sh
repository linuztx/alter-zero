#!/usr/bin/env bash
# Phase 179 — an idle screen draws only what changes: waiting prompts, a settled agent's row, the ↓ band, a quiet background shell

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# An idle session costs nothing it does not show (docs/performance/idle.md).
# Screens that wait on the user used to keep the 32 ms animation chain running
# for as long as they were up: a permission prompt (the whole prompt
# re-rendered ~31 times a second, 6.5% of a core), a question, a settled
# subagent's row lingering on the roster, the ↓ band's details page. Under
# them, threads polled what they waited on: the gate its cancel twenty times
# a second, the lead its foreground agents thirty-three, and every
# background shell's monitor its child fifty.
#
# Measured, not eyeballed: `tmux pipe-pane` captures every byte the app
# writes, and a frame is one synchronized update (`ESC[?2026h`). On Linux the
# process's context switches are read from /proc as well: every wakeup of
# every thread is one. Each screen is held to what it shows: a still one
# writes nothing, one with a clock or a blink writes a frame when its reading
# changes, and a positive control proves the meter counts.
S179="${S}_idle"
SYNC=$'\e[?2026h'

# frames SESSION SECONDS → the synchronized frames written over the window
frames() {
	local sess="$1" secs="$2" log
	log="$SMOKE_TMP/frames.$sess.$RANDOM"
	: >"$log"
	tmux pipe-pane -t "$sess" -o "cat >> $log"
	sleep "$secs"
	tmux pipe-pane -t "$sess"
	grep -aoF "$SYNC" "$log" | wc -l | tr -d ' '
}

# switches PID → the process's context switches so far, every thread; nothing
# where there is no /proc (macOS)
switches() {
	local pid="$1"
	[ -d "/proc/$pid/task" ] || return 0
	cat /proc/"$pid"/task/*/status 2>/dev/null |
		awk '/ctxt_switches/ { n += $2 } END { print n + 0 }'
}

# wakeups SESSION SECONDS → the process's wakeups over the window, or nothing
wakeups() {
	local pid before after
	pid="$(tmux list-panes -t "$1" -F '#{pane_pid}' | head -1)"
	before="$(switches "$pid")"
	sleep "$2"
	after="$(switches "$pid")"
	if [ -n "$before" ] && [ -n "$after" ]; then echo $((after - before)); fi
}

pane_lacks() { ! pane_has "$@"; }

# 1. The meter itself: an active turn animates its status line, so it MUST
#    write — otherwise every zero below would only prove the meter broken.
launch "${S179}_on" 100 30 "$APP_ABS"
submit "${S179}_on" '!sleep 30'
wait_for 10 "${S179}_on" -F "Running…" || fail "the control turn never started"
control="$(frames "${S179}_on" 1)"
echo "== an active turn wrote $control frames in 1 s (the control)"
[ "$control" -ge 10 ] || fail "the control wrote $control frames in 1 s: the meter proves nothing"
tmux kill-session -t "${S179}_on"

# 2. A permission prompt over the main turn's own call: a still frame, and a
#    tool thread asleep on the gate until the answer or the Esc.
launch "${S179}_pm" 100 30 "$APP_ABS"
submit "${S179}_pm" "write a file that needs permission"
prompt="$(wait_pane 15 "${S179}_pm" -F "Do you want")" || fail "no permission prompt"
dump "the waiting prompt" "$prompt"
got="$(frames "${S179}_pm" 2)"
echo "== a waiting permission prompt wrote $got frames in 2 s"
[ "$got" -eq 0 ] || fail "a waiting permission prompt repainted $got times in 2 s over a page that did not change"
woke="$(wakeups "${S179}_pm" 2)"
if [ -n "$woke" ]; then
	echo "== …and woke the process $woke times in 2 s"
	[ "$woke" -le 6 ] || fail "a waiting prompt woke the process $woke times in 2 s (the gate's cancel poll alone was 40)"
fi
keys "${S179}_pm" Escape
poll 5 pane_lacks "${S179}_pm" -F "Do you want" || fail "Esc did not close the prompt"
tmux kill-session -t "${S179}_pm"

# 3. A subagent's permission prompt: the live agent tree over it blinks, so
#    a frame each half second — and the lead's wait on the agent sleeps.
launch "${S179}_ap" 100 40 "$APP_ABS"
submit "${S179}_ap" "run a subagent that needs permission"
prompt="$(wait_pane 20 "${S179}_ap" -F "Do you want")" || fail "no subagent permission prompt"
dump "the subagent's waiting prompt" "$prompt"
got="$(frames "${S179}_ap" 2)"
echo "== a subagent's waiting prompt wrote $got frames in 2 s"
[ "$got" -ge 2 ] || fail "the live agent tree over the prompt stopped blinking ($got frames in 2 s)"
[ "$got" -le 8 ] || fail "a subagent's waiting prompt repainted $got times in 2 s for a blink of two a second"
woke="$(wakeups "${S179}_ap" 2)"
if [ -n "$woke" ]; then
	echo "== …and woke the process $woke times in 2 s"
	[ "$woke" -le 24 ] || fail "a subagent's waiting prompt woke the process $woke times in 2 s (the lead's poll alone was over 60)"
fi
tmux kill-session -t "${S179}_ap"

# 4. A question: its idle countdown reads in whole seconds — a frame a second.
launch "${S179}_ak" 100 30 "$APP_ABS"
submit "${S179}_ak" "ask me a question"
question="$(wait_pane 15 "${S179}_ak" -F "Timeout:")" || fail "no question"
dump "the waiting question" "$question"
got="$(frames "${S179}_ak" 3)"
echo "== a waiting question wrote $got frames in 3 s"
[ "$got" -ge 2 ] || fail "the question's countdown stopped ticking ($got frames in 3 s)"
[ "$got" -le 5 ] || fail "a waiting question repainted $got times in 3 s for a countdown that reads in seconds"
tmux kill-session -t "${S179}_ak"

# 5. A settled subagent's row lingering on the roster: a still row. Its
#    sweep books the one frame that removes it, 30 s out (Phase 53 sees it
#    go). The agent settles after the lead's first reply, and the lead answers
#    its completion in a second turn: both summaries, then the stillness.
launch "${S179}_ag" 100 30 "$APP_ABS"
submit "${S179}_ag" "run a subagent please"
wait_summaries 90 "${S179}_ag" 2 -S -400 >/dev/null || fail "the agent's completion was never answered"
roster="$(wait_pane 5 "${S179}_ag" -F "● main")" || fail "the settled agent's row was already gone"
dump "the settled roster" "$roster"
got="$(frames "${S179}_ag" 2)"
echo "== a lingering settled agent wrote $got frames in 2 s"
[ "$got" -eq 0 ] || fail "a settled agent's lingering row repainted $got times in 2 s"
tmux kill-session -t "${S179}_ag"

# 6. The ↓ band's details page over a quiet background shell: its Runtime
#    reads in whole seconds, so about a frame a second — and no more.
launch -c "$(work_dir)" "${S179}_bg" 100 30 "$APP_ABS"
submit "${S179}_bg" '!sleep 1000'
wait_for 8 "${S179}_bg" -F "(ctrl+b to run in background)" || fail "the shell never offered Ctrl+B"
keys "${S179}_bg" C-b
wait_for 10 "${S179}_bg" -F "· 1 shell" || fail "the shell never backgrounded"
keys "${S179}_bg" Down # focus the footer's shell indicator
sleep 0.3
keys "${S179}_bg" Enter # open the list
sleep 0.4
keys "${S179}_bg" Enter # open the details page
band="$(wait_pane 5 "${S179}_bg" -F "Runtime:")" || fail "the details page never opened"
dump "the details page" "$band"
got="$(frames "${S179}_bg" 3)"
echo "== the details page wrote $got frames in 3 s"
[ "$got" -ge 2 ] || fail "the details page's Runtime stopped ticking ($got frames in 3 s)"
[ "$got" -le 5 ] || fail "the details page repainted $got times in 3 s for a clock that reads in seconds"

# 7. The same shell, quiet past its monitor's busy window with the band shut:
#    a wakeup a second, where its monitor used to poll fifty times.
keys "${S179}_bg" Escape
poll 5 pane_lacks "${S179}_bg" -F "Runtime:" || fail "Esc did not close the band"
sleep 5 # MONITOR_BUSY_QUIET: the monitor polls fast for 5 s after the last output
woke="$(wakeups "${S179}_bg" 2)"
if [ -n "$woke" ]; then
	echo "== a quiet background shell woke the process $woke times in 2 s"
	[ "$woke" -le 8 ] || fail "a quiet background shell woke the process $woke times in 2 s (its monitor's poll alone was 100)"
fi
tmux kill-session -t "${S179}_bg"
