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
# an age note that changes by the minute. This phase leaves six sessions in
# those states, set up side by side, and watches all of them over one window:
#   1. a still screen writes nothing to the terminal — after a turn, with
#      finished agents on the roster, with a permission prompt waiting, with
#      the /model picker open, with a silent shell in the background (the
#      bytes `tmux pipe-pane` sees, on every platform);
#   2. and wakes no thread for it — the voluntary context switches of every
#      thread of the process, read from /proc (Linux; skipped where there is
#      none). None at all in the still states. The shell's monitor backs off
#      to a look a second, and the question's countdown repaints once a
#      second (two wakeups, the runtime's timer wheel taking two steps to a
#      deadline a second away), so each gets a budget — far below the
#      hundreds a window cost before.
# Tagged serial: it measures over a window, so it runs alone.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S179T="${S}_idleturn"
S179A="${S}_idleagents"
S179P="${S}_idleperm"
S179S="${S}_idleshell"
S179Q="${S}_idleask"
S179M="${S}_idlemodel"
I179_WINDOW=4

launch "$S179T" 100 30
launch "$S179A" 100 30
launch "$S179P" 100 40
launch -c "$(work_dir)" "$S179S" 100 30 "$APP_ABS"
launch "$S179Q" 100 40
launch "$S179M" 100 30
submit "$S179T" "$USER_MSG"
submit "$S179A" "run some agents"
submit "$S179P" "permission demo please"
submit "$S179S" "!sleep 600"
submit "$S179Q" "ask me some questions"
submit "$S179M" "/model"

wait_for 30 "$S179T" -E "^$SUMMARY_RE" || fail "the turn never settled"
wait_for 30 "$S179P" -F "Do you want to create hello.py?" || fail "no permission prompt"
wait_for 30 "$S179Q" -F "Timeout: " || fail "no question modal with its countdown"
wait_for 10 "$S179M" -F "Select model" || fail "no /model picker"
wait_for 10 "$S179S" -F "(ctrl+b to run in background)" || fail "the command never offered ctrl+b"
keys "$S179S" C-b
wait_for 10 "$S179S" -F "· 1 shell" || fail "the command never moved to the background"
wait_for 60 "$S179A" -E "^$SUMMARY_RE" || fail "the agents turn never settled"
wait_for 5 "$S179A" -F "◯ general-purpose" || fail "no finished agent lingering on the roster"
# Past the last frames the states' own arrivals asked for.
sleep 1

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

declare -A I179_PID I179_BEFORE
I179_SESSIONS=("$S179T" "$S179A" "$S179P" "$S179M" "$S179S" "$S179Q")
for sess in "${I179_SESSIONS[@]}"; do
	: >"$SMOKE_TMP/$sess.bytes"
	tmux pipe-pane -t "$sess" -o "cat >> $SMOKE_TMP/$sess.bytes"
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
	I179_BYTES[$sess]="$(wc -c <"$SMOKE_TMP/$sess.bytes" | tr -d ' ')"
done

# name SESSION BYTES-MUST-BE-ZERO WAKEUP-BUDGET
i179_check() {
	local name="$1" sess="$2" still="$3" budget="$4" bytes woke
	bytes="${I179_BYTES[$sess]}"
	woke="${I179_WOKE[$sess]:-}"
	note "$name: ${bytes} bytes to the terminal, ${woke:-unmeasured} wakeups in ${I179_WINDOW}s"
	if [ "$still" = still ] && [ "$bytes" != 0 ]; then
		dump "$name" "$(pane "$sess")"
		fail "$name: a still screen wrote ${bytes} bytes in ${I179_WINDOW}s — something repaints it with nothing changed"
	fi
	if [ -n "$woke" ] && [ "$woke" -gt "$budget" ]; then
		dump "$name" "$(pane "$sess")"
		fail "$name: the process woke ${woke} times in ${I179_WINDOW}s (budget ${budget}) — something polls while the user is away"
	fi
}

i179_check "after a turn" "$S179T" still 2
i179_check "finished agents lingering on the roster" "$S179A" still 2
i179_check "a permission prompt waiting" "$S179P" still 2
i179_check "the /model picker open" "$S179M" still 2
i179_check "a silent shell in the background" "$S179S" still 20
i179_check "a question waiting, its countdown running" "$S179Q" moving 16
if [ -z "${I179_PID[$S179T]}" ]; then
	note "no /proc to count wakeups in; only the repaints were checked"
fi
