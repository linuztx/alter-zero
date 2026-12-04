#!/usr/bin/env bash
# Phase 177 — shell commands and session steps fold into the collapsed group

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# docs/tools/tool-groups.md *Shell commands* and *Session steps*. Every other phase
# but 146 and 147 runs with ALTER_ZERO_VERBOSE=1 exported, so its per-call
# cells stay; this launch drops it, so the session comes up in the DEFAULT,
# where a `bash` command and the steps that work the program it left running
# fold into the one collapsed group:
#   - the offline `shell` demo runs `pwd && ls -la`, described the way a live
#     model describes it, then thinks: through the thought the group's
#     headline is that description — `● Showing current directory and list
#     its contents…` — over `⎿  $ pwd && ls -la`, not a cell of its own;
#   - it then launches a setup wizard that stops at its prompt and answers it
#     with `bashsend`, and thinks again: the headline is the launch's own
#     description, `● Run the setup wizard…`, over the answer's row, which
#     names the session by its command and says it waits for input —
#     `⎿  $ ./configure.sh ← demo⏎ (waiting for input)`;
#   - once the reply starts, ONE settled line above it — `Ran 2 shell
#     commands, typed into 1 session (ctrl+o to expand)` — with no `Bash(` or
#     `BashSend(` cell, no `Waiting for input · session` row and no frame line
#     on the screen, bullet-less at the edge;
#   - Ctrl+O still shows every call whole;
#   - the `parallel` demo's three pings, one of which cannot resolve its
#     host, settle as `Ran 3 shell commands · 1 errored (ctrl+o to expand)`,
#     the count in the line's own dim.
S177="${S}_shellgroups"
APP177="env ${CFG_ENV_NOHIST/ ALTER_ZERO_VERBOSE=1/} ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN"
LINE177="Ran 2 shell commands, typed into 1 session (ctrl+o to expand)"
PINGS177="Ran 3 shell commands · 1 errored (ctrl+o to expand)"
case "$APP177" in
*ALTER_ZERO_VERBOSE*) fail "the launch string still sets ALTER_ZERO_VERBOSE: $APP177" ;;
esac

launch "$S177" 100 40 "env -u ALTER_ZERO_VERBOSE ${APP177#env }"
submit "$S177" "run some shell commands"

# The user's own example, through the thought after it: the description over
# the command.
described="$(wait_pane 15 "$S177" -F "Showing current directory and list its contents… (ctrl+o to expand)")" ||
	fail "the open group's headline is not the command's description"
dump "captured pane (the described command, through the thought after it)" "$described"
expect_has "$described" -F "  ⎿  \$ pwd && ls -la" "the group's row does not show the command"
expect_lacks "$described" -F "Bash(pwd && ls -la)" "the command got a cell of its own"
expect_lacks "$described" -F "Thinking…" "a thinking block opened under the open group"

# The wizard's answer, through the second thought: the launch's description
# over the session's command, what was typed, and where the session stands.
answered="$(wait_pane 15 "$S177" -F "  ⎿  \$ ./configure.sh ← demo⏎ (waiting for input)")" ||
	fail "the answer's row does not name the session by its command and say it waits for input"
dump "captured pane (an answer typed into the wizard, through the thought after it)" "$answered"
expect_has "$answered" -F "Run the setup wizard… (ctrl+o to expand)" "the answer did not keep the launch's description as the headline"
for cell in "Bash(./configure.sh)" "BashSend(" "session b7x2k9m1q"; do
	expect_lacks "$answered" -F "$cell" "the open group showed this instead of folding it: $cell"
done

wait_summaries 25 "$S177" 1 >/dev/null || fail "the shell demo never finished"
settled="$(pane "$S177" -S -400)"
dump "captured pane + scrollback (the shell demo, settled)" "$settled"
expect_eq "$(grep -cF "$LINE177" <<<"$settled")" "1" "the run did not settle as exactly one line"
expect_eq "$(grep -cxF "$LINE177" <<<"$settled")" "1" "the settled line is not bullet-less at the edge"
for cell in "Bash(" "BashSend(" "Waiting for input · session" "Running (session" "Exit code: 0"; do
	expect_lacks "$settled" -F "$cell" "the collapsed run left this on the screen: $cell"
done
for headline in "Showing current directory and list its contents…" "Run the setup wizard…"; do
	expect_lacks "$settled" -F "$headline" "a live headline was left behind in scrollback: $headline"
done
group_line="$(grep -nF "$LINE177" <<<"$settled" | head -1 | cut -d: -f1)"
reply_line="$(grep -nF "Done: the wizard created" <<<"$settled" | head -1 | cut -d: -f1)"
if [ -z "$group_line" ] || [ -z "$reply_line" ] || [ "$group_line" -ge "$reply_line" ]; then
	fail "the group's line and the reply that closed it are out of order (rows ${group_line:-none}, ${reply_line:-none})"
fi

# Ctrl+O shows every call whole — the group is only what the conversation shows.
keys "$S177" C-o
wait_for 5 "$S177" -F "T R A N S C R I P T" || fail "Ctrl+O did not open the transcript"
keys "$S177" Home
sleep 0.4
top="$(pane "$S177")"
keys "$S177" End
sleep 0.4
bottom="$(pane "$S177")"
dump "the transcript, top" "$top"
dump "the transcript, bottom" "$bottom"
for cell in "Bash(pwd && ls -la)" "Bash(./configure.sh)" "BashSend(./configure.sh ← demo⏎)" "BashSend(./configure.sh ← y⏎)"; do
	expect_has "$top
$bottom" -F "$cell" "Ctrl+O does not expand $cell"
done
keys "$S177" q
wait_for 5 "$S177" -E '^❯' || fail "q did not close the transcript"

# A command that errored is counted: one of the three pings cannot resolve its
# host. The count is dim, never red.
submit "$S177" "run three pings in parallel"
wait_summaries 25 "$S177" 2 >/dev/null || fail "the parallel demo never finished"
pings="$(pane "$S177" -S -400)"
dump "captured pane + scrollback (three pings, one errored)" "$pings"
expect_eq "$(grep -cF "$PINGS177" <<<"$pings")" "1" "the three pings did not settle as one line counting the failure"
expect_lacks "$pings" -F "Bash(ping -c 20" "a ping kept a cell of its own"

keys "$S177" C-c
wait_gone 10 "$S177" || fail "the app did not quit on Ctrl+C"
