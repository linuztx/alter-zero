#!/usr/bin/env bash
# Phase 179 — an idle app sleeps: a still screen repaints nothing and wakes no thread
# smoke: tags=serial
#
# The app idles in a terminal all day, and an idle app should cost nothing
# (docs/performance/idle-cpu.md). It did not: the draw tick re-armed a 32 ms
# frame for everything that could ever animate, so a permission prompt left
# open, a finished agent lingering on the roster or an agent's session view
# repainted an unchanged screen thirty times a second; the thread waiting on a
# permission or a question polled its cancel flag twenty times a second; and a
# background shell's monitor looked at its silent child fifty times a second
# for as long as it ran; an open /model picker redrew every ten seconds for
# an age note that changes by the minute; and while a subagent's permission
# prompt waited, the lead's thread polled its agents thirty times a second.
# This phase leaves eleven sessions in those states, set up side by side, and
# watches all of them over one window:
#   1. a still screen writes nothing to the terminal — after a turn, out of
#      focus with the half-hour wait for a recap running
#      (docs/slash-commands/recap.md), with finished agents on the roster,
#      with a permission prompt waiting, with the /model picker open, with an
#      empty spinner search or with a silent or noisy shell in the background
#      (measured with `tmux pipe-pane`);
#   2. a screen that moves with the clock draws a frame each time it changes,
#      no fewer and not many more — a question's countdown, the ↓ details
#      page's elapsed time, the live agent tree blinking over a subagent's prompt
#      (synchronized updates, `ESC[?2026h`, counted). Too few is a frame the
#      app should have booked and never did, and the meter's own control: a
#      blind pipe would pass every still screen above;
#   3. and none of it wakes a thread more than it shows — the voluntary
#      context switches of every thread of the process, read from /proc
#      (Linux; skipped where there is none). A busy log wakes its reader,
#      so only check for terminal silence in that session.
#      The shell's monitor backs off to a look a second, and a frame booked a
#      second ahead costs two wakeups (the runtime's timer wheel takes two
#      steps to a deadline that far), so each moving state gets a budget —
#      far below the hundreds a window cost before.
# Tagged serial: it measures over a window, so it runs alone.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S179T="${S}_idleturn"
S179A="${S}_idleagents"
S179P="${S}_idleperm"
S179S="${S}_idleshell"
S179Q="${S}_idleask"
S179M="${S}_idlemodel"
S179G="${S}_idleagentperm"
S179D="${S}_idledetails"
S179N="${S}_noisy"
S179F="${S}_filtered"
S179R="${S}_idleaway"
I179_WINDOW=4
I179_SYNC=$'\e[?2026h' # one frame: a synchronized update

launch "$S179T" 100 30
launch "$S179A" 100 30
launch "$S179P" 100 40
launch -c "$(work_dir)" "$S179S" 100 30 "$APP_ABS"
launch "$S179Q" 100 40
launch "$S179M" 100 30
launch "$S179G" 100 40
launch -c "$(work_dir)" "$S179D" 100 30 "$APP_ABS"
launch -c "$(work_dir)" "$S179N" 100 30 "$APP_ABS"
launch "$S179F" 100 30
launch "$S179R" 100 30 "env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=50 ALTER_ZERO_CHUNK_DELAY_MS=1 ALTER_ZERO_AUTO_RECAP_SECS=1800 $BIN"
submit "$S179T" "$USER_MSG"
submit "$S179A" "run some agents"
submit "$S179P" "permission demo please"
submit "$S179S" "!sleep 600"
submit "$S179Q" "ask me some questions"
submit "$S179M" "/model"
submit "$S179G" "subagent permission demo please"
submit "$S179D" "!sleep 600"
submit "$S179N" '!i=0; while true; do echo log-$i; i=$((i+1)); sleep 0.1; done'
submit "$S179F" "/spinner"
wait_for 5 "$S179F" -F "Select spinner" || fail "no spinner picker"
type_text "$S179F" "zzzz"
wait_for 5 "$S179F" -F "No matching spinners" || fail "the empty search still has a preview"

wait_for 30 "$S179T" -E "^$SUMMARY_RE" || fail "the turn never settled"
# A recap is wanted from the third turn on, and its wait runs from the moment
# the terminal says it lost the focus (ESC [ O). Turns of a moment each: the
# finished agents leave the roster half a minute after they settle, and the
# window has to open before they do.
for turn in 1 2 3; do
	submit "$S179R" "show me table $turn"
	wait_summaries 30 "$S179R" "$turn" -S -500 >/dev/null || fail "turn $turn before the wait for a recap never settled"
done
tmux send-keys -t "$S179R" -H 1b 5b 4f
wait_for 30 "$S179P" -F "Do you want to create hello.py?" || fail "no permission prompt"
wait_for 30 "$S179Q" -F "Timeout: " || fail "no question modal with its countdown"
wait_for 10 "$S179M" -F "Select model" || fail "no /model picker"
wait_for 30 "$S179G" -F "Do you want" || fail "no subagent permission prompt"
for sess in "$S179S" "$S179D" "$S179N"; do
	wait_for 10 "$sess" -F "(ctrl+b to run in background)" || fail "the command never offered ctrl+b"
	keys "$sess" C-b
	wait_for 10 "$sess" -F "· 1 shell" || fail "the command never moved to the background"
done
keys "$S179D" Down # the footer's shell indicator, lit on the theme's accent (phase 42)
wait_for 5 "$S179D" -e -- -F "48;2;137;220;235m1 shell" || fail "↓ never lit the footer's shell indicator"
keys "$S179D" Enter # the ↓ manager's list
wait_for 5 "$S179D" -F "Enter to view" || fail "Enter on the lit indicator never opened the ↓ manager's list"
keys "$S179D" Enter # the shell's details page
wait_for 5 "$S179D" -F "Waiting for output…" || fail "the ↓ details page never opened"
wait_for 60 "$S179A" -E "^$SUMMARY_RE" || fail "the agents turn never settled"
wait_for 5 "$S179A" -F "◯ general-purpose" || fail "no finished agent lingering on the roster"

# The app's process in SESSION: the pane's, or its child's when a shell
# stands between them.
i179_pid() {
	local pid exe want
	want="$BIN_ABS"
	pid="$(tmux display-message -p -t "$1" '#{pane_pid}')"
	for pid in "$pid" $(cat "/proc/$pid/task/$pid/children" 2>/dev/null); do
		exe="$(readlink -f "/proc/$pid/exe" 2>/dev/null)"
		if [ "$exe" = "$want" ]; then
			echo "$pid"
			return
		fi
	done
}
# "tid voluntary-switches" for each thread of PID.
i179_threads() {
	local t
	for t in /proc/"$1"/task/*; do
		awk -v tid="${t##*/}" '/^voluntary_ctxt_switches/ {print tid, $2}' "$t/status" 2>/dev/null
	done
}
# The wakeups between two i179_threads readings, over the threads in both.
i179_wakeups() {
	join <(sort <<<"$1") <(sort <<<"$2") | awk '{n += $3 - $2} END {print n + 0}'
}

declare -A I179_PID I179_BEFORE I179_FROM I179_SEEN
I179_STILL=("$S179T" "$S179R" "$S179A" "$S179P" "$S179M" "$S179S" "$S179N" "$S179F")
I179_SESSIONS=("${I179_STILL[@]}" "$S179Q" "$S179G" "$S179D")
for sess in "${I179_SESSIONS[@]}"; do
	: >"$SMOKE_TMP/$sess.bytes"
	tmux pipe-pane -t "$sess" -o "cat >> $SMOKE_TMP/$sess.bytes"
done
# Whether no still screen has written a byte for a second of samples: the
# frames their states' own arrivals asked for are all drawn. Polled, so it
# keeps its state in globals: the sizes it last saw and the samples since
# one changed.
I179_QUIET=0
I179_QUIET_TICKS="$(smoke_ticks 1)"
i179_quiet() {
	local sess size moved=0
	for sess in "${I179_STILL[@]}"; do
		size="$(wc -c <"$SMOKE_TMP/$sess.bytes" | tr -d ' ')"
		if [ "$size" != "${I179_SEEN[$sess]:-}" ]; then
			moved=1
			I179_SEEN[$sess]="$size"
		fi
	done
	if [ "$moved" = 1 ]; then I179_QUIET=0; else I179_QUIET=$((I179_QUIET + 1)); fi
	[ "$I179_QUIET" -ge "$I179_QUIET_TICKS" ]
}
# The window opens once those frames are drawn, however long a loaded
# machine takes to draw them. A still screen that never goes quiet opens it
# at the cap all the same: the window then names it and dumps what it shows.
poll 10 i179_quiet || note "a still screen kept writing for 10s; the window names it"
for sess in "${I179_SESSIONS[@]}"; do
	I179_FROM[$sess]="$(wc -c <"$SMOKE_TMP/$sess.bytes" | tr -d ' ')"
	I179_PID[$sess]="$(i179_pid "$sess")"
	if [ -n "${I179_PID[$sess]}" ]; then
		I179_BEFORE[$sess]="$(i179_threads "${I179_PID[$sess]}")"
	fi
done
sleep "$I179_WINDOW" # the window the still screens must stay still through
declare -A I179_WOKE I179_BYTES
for sess in "${I179_SESSIONS[@]}"; do
	if [ -n "${I179_PID[$sess]}" ]; then
		I179_WOKE[$sess]="$(i179_wakeups "${I179_BEFORE[$sess]}" "$(i179_threads "${I179_PID[$sess]}")")"
	fi
	tmux pipe-pane -t "$sess"
	# The bytes written since the window opened.
	tail -c +"$((I179_FROM[$sess] + 1))" "$SMOKE_TMP/$sess.bytes" >"$SMOKE_TMP/$sess.window"
	I179_BYTES[$sess]="$(wc -c <"$SMOKE_TMP/$sess.window" | tr -d ' ')"
done

# name SESSION WAKEUP-BUDGET [MIN-FRAMES MAX-FRAMES]
# With no frame range the screen is still, and must write nothing at all.
# With one it moves with the clock: it must draw at least MIN frames over
# the window — proof its clock still books them, and the meter's own control
# — and at most MAX, and (where /proc counts them) wake the process.
i179_check() {
	local name="$1" sess="$2" budget="$3" min="${4:-}" max="${5:-}" bytes frames woke
	bytes="${I179_BYTES[$sess]}"
	frames="$(grep -aoF "$I179_SYNC" "$SMOKE_TMP/$sess.window" | wc -l | tr -d ' ')"
	woke="${I179_WOKE[$sess]:-}"
	note "$name: ${bytes} bytes, ${frames} frames to the terminal, ${woke:-unmeasured} wakeups in ${I179_WINDOW}s"
	if [ -z "$min" ] && [ "$bytes" != 0 ]; then
		dump "$name" "$(pane "$sess")"
		fail "$name: a still screen wrote ${bytes} bytes in ${I179_WINDOW}s — something repaints it with nothing changed"
	fi
	if [ -n "$min" ] && [ "$frames" -lt "$min" ]; then
		dump "$name" "$(pane "$sess")"
		fail "$name: ${frames} frames in ${I179_WINDOW}s, fewer than the ${min} its clock needs — a frame it should have booked never came"
	fi
	if [ -n "$max" ] && [ "$frames" -gt "$max" ]; then
		dump "$name" "$(pane "$sess")"
		fail "$name: ${frames} frames in ${I179_WINDOW}s, more than the ${max} its clock can need — something redraws it between changes"
	fi
	if [ -n "$min" ] && [ "$woke" = 0 ]; then
		fail "$name: its screen moved but the process never woke — the wakeup meter is reading the wrong process"
	fi
	if [ -n "$woke" ] && [ -n "$budget" ] && [ "$woke" -gt "$budget" ]; then
		dump "$name" "$(pane "$sess")"
		fail "$name: the process woke ${woke} times in ${I179_WINDOW}s (budget ${budget}) — something polls while the user is away"
	fi
}

i179_check "after a turn" "$S179T" 2
i179_check "out of focus, the wait for a recap running" "$S179R" 2
i179_check "finished agents lingering on the roster" "$S179A" 2
i179_check "a permission prompt waiting" "$S179P" 2
i179_check "the /model picker open" "$S179M" 2
i179_check "a silent shell in the background" "$S179S" 20
i179_check "a spinner search without matches" "$S179F" 2
# The monitor and event loop must wake to read the log. Only the terminal
# must stay silent until we actually look at the output.
i179_check "a noisy shell behind the composer" "$S179N" ""
keys "$S179N" Down Enter Enter
wait_for 5 "$S179N" -E 'log-[0-9]+' || fail "the details page lost the hidden log"
i179_check "a question waiting, its countdown running" "$S179Q" 16 3 7
i179_check "the ↓ details page over a silent shell" "$S179D" 24 3 7
i179_check "a subagent's permission prompt waiting, its agent tree blinking" "$S179G" 30 6 12
if [ -z "${I179_PID[$S179T]}" ]; then
	note "no /proc to count wakeups in; only the repaints were checked"
fi
