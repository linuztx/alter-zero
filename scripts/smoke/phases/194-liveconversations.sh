#!/usr/bin/env bash
# Phase 194 — live conversations: switch away from a working conversation and back
#
# Several conversations live in one session (docs/sessions/live-conversations.md):
# the one on screen, and the others parked out of sight while they work. The
# demo's every reply waits five seconds before it streams, the window each
# switch below lands in. In order:
#   1. a turn is under way when /resume opens this directory's saved
#      conversation: the screen rebuilds from the saved one, and ← opens the
#      command center on it, the conversation left behind listed under it as
#      Working;
#   2. the parked turn finishes out of sight: a toast says so, and its row
#      reads Ready;
#   3. Enter on it switches back: its whole exchange is on screen, and the
#      saved conversation, idle, was closed rather than parked — /agents has
#      nothing to list;
#   4. a turn that raises a permission prompt while parked: the toast says
#      it needs you, the Needs you tab counts it, and Enter on it brings the
#      prompt up on screen, where it is answered;
#   5. the quit guard: Ctrl+C with another conversation working toasts
#      instead of quitting, and a second Ctrl+C quits — the parked turn's
#      message written to its own conversation's file, never the other's.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S194="${S}_liveconvs"
L194_TITLE="Agent command center"
L194_SAVED="smoke194 saved question"
# The app runs in a directory of its own, recorded as its physical path, so
# the command center and the picker list the one saved conversation below.
WORK194="$(cd "$(work_dir liveconvs)" && pwd -P)"
DAY194="$SMOKE_SESSIONS/2026/12/01"
mkdir -p "$DAY194"
{
	printf '{"timestamp":"2026-12-01T09:00:00.000Z","type":"session_meta","payload":{"id":"smoke-194-saved","timestamp":"2026-12-01T09:00:00.000Z","cwd":"%s","model":"dummy_model_name","originator":"alter-zero","version":"0.1.0"}}\n' "$WORK194"
	printf '{"timestamp":"2026-12-01T09:00:01.000Z","type":"message","payload":{"role":"user","text":"%s","timestamp":"9:00 AM"}}\n' "$L194_SAVED"
	printf '{"timestamp":"2026-12-01T09:00:02.000Z","type":"message","payload":{"role":"assistant","text":"The saved answer.","timestamp":"9:00 AM"}}\n'
} >"$DAY194/rollout-2026-12-01T09-00-00-19419419.jsonl"
APP194="env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=5000 $BIN_ABS"

# l194_resume_saved — /resume, mid-turn, and Enter on the saved conversation:
# the screen is rebuilt from it.
l194_resume_saved() {
	type_text "$S194" "/resume"
	wait_for 5 "$S194" -F "Resume a saved chat" || fail "the palette never listed /resume"
	keys "$S194" Enter
	wait_for 5 "$S194" -F "Resume a previous session" || fail "/resume did not open the picker mid-turn"
	wait_for 5 "$S194" -F "$L194_SAVED" || fail "the picker does not list the saved conversation"
	keys "$S194" Enter
	wait_pane 10 "$S194" -E "^❯ $L194_SAVED"
}

launch -c "$WORK194" "$S194" 100 40 "$APP194"

# 1. A turn under way; /resume opens the saved conversation beside it.
submit "$S194" "smoke194 first"
wait_for 5 "$S194" -F "esc to interrupt" || fail "the first turn never started"
l194_saved="$(l194_resume_saved)" || fail "the pick did not put the saved conversation on screen"
dump "/resume mid-turn — the saved conversation" "$l194_saved"
expect_has "$l194_saved" -F "The saved answer." "the saved conversation's reply is not on screen"
expect_lacks "$l194_saved" -F "smoke194 first" "the conversation that left is still on screen"
expect_lacks "$l194_saved" -F "esc to interrupt" "the parked turn's status line is on screen"
keys "$S194" Left
l194_center="$(wait_pane 5 "$S194" -F "$L194_TITLE")" || fail "← did not open the command center"
dump "← — the conversation left behind, working" "$l194_center"
expect_has "$l194_center" -E "^  ❯ ● main +$L194_SAVED +Ready" "the page did not open on the conversation in view"
expect_has "$l194_center" -E '^    ◯ conversation +smoke194 first +Working +[0-9]' "the conversation left behind is not listed as working"
expect_has "$l194_center" -E '^ +All \(2\) +Needs you \(0\) +Working \(1\) +Ready \(1\) +Inactive \(0\)' "the tabs do not count the two live conversations"
# The parked turn's clock is the boundary's, read again for each frame of
# the open page: it moves with nothing else on screen animating.
wait_for 5 "$S194" -E '^    ◯ conversation +smoke194 first +Working +([1-9]|[0-9]{2,})s$' ||
	fail "the parked turn's time stands still on the page"

# 2. The parked turn finishes out of sight.
l194_done="$(wait_pane 20 "$S194" -F 'Conversation "smoke194 first" finished')" ||
	fail "no toast said the parked conversation finished"
dump "the parked turn finished" "$l194_done"
expect_has "$(wait_pane 5 "$S194" -E '^    ◯ conversation +smoke194 first +Ready')" \
	-E '^    ◯ conversation +smoke194 first +Ready' "the finished conversation's row does not read Ready"

# 3. Enter on it: back to the first conversation, the saved one closed.
keys "$S194" Down
wait_for 5 "$S194" -E '^  ❯ ◯ conversation +smoke194 first' || fail "↓ did not highlight the conversation left behind"
expect_has "$(pane "$S194")" -F "Enter to switch · x to close" "a ready conversation's hint does not offer the switch and the close"
keys "$S194" Enter
l194_back="$(wait_pane 10 "$S194" -S -200 -- -E '^❯ smoke194 first')" || fail "Enter did not switch back to the first conversation"
dump "Enter — back to the first conversation" "$l194_back"
expect_lacks "$l194_back" -F "$L194_TITLE" "the page stayed open over the switch"
expect_lacks "$l194_back" -F "$L194_SAVED" "the saved conversation is still on screen"
expect_eq "$(printf '%s\n' "$l194_back" | grep -cE "^$SUMMARY_RE")" "1" "the turn that finished out of sight did not settle on screen"
type_text "$S194" "/agents"
wait_for 5 "$S194" -F "Open the agent command center" || fail "the palette never listed /agents"
keys "$S194" Enter
wait_for 5 "$S194" -F "No agents in this conversation" ||
	fail "the saved conversation stayed live after it was left idle"

# 4. A permission prompt raised while parked.
submit "$S194" "permission demo please"
wait_for 5 "$S194" -F "esc to interrupt" || fail "the permission turn never started"
l194_resume_saved >/dev/null || fail "the pick did not put the saved conversation on screen again"
l194_needs="$(wait_pane 15 "$S194" -F 'Conversation "smoke194 first" needs you')" ||
	fail "no toast said the parked conversation needs you"
dump "the parked turn asks" "$l194_needs"
expect_lacks "$l194_needs" -F "Do you want to create hello.py?" "the parked conversation's prompt is on screen"
keys "$S194" Left
l194_waiting="$(wait_pane 5 "$S194" -E '^ +All \(2\) +Needs you \(1\)')" || fail "the Needs you tab does not count the parked conversation"
dump "← — the parked conversation needs you" "$l194_waiting"
# A conversation is named by its first message, not its newest.
expect_has "$l194_waiting" -E '^    ◯ conversation +smoke194 first +Needs input' "the parked conversation's row does not say it needs input"
keys "$S194" Down
l194_asks="$(wait_pane 5 "$S194" -E '^  ❯ ◯ conversation +smoke194 first')" || fail "↓ did not highlight the waiting conversation"
dump "↓ — what it waits for" "$l194_asks"
expect_has "$l194_asks" -F "hello.py" "the waiting conversation's details do not say what it asks"
keys "$S194" Enter
l194_prompt="$(wait_pane 10 "$S194" -F "Do you want to create hello.py?")" || fail "the switch did not bring the prompt up"
dump "Enter — the prompt, on screen" "$l194_prompt"
expect_lacks "$l194_prompt" -F "$L194_SAVED" "the saved conversation is still on screen under the prompt"
keys "$S194" 3
l194_answered="$(wait_pane 15 "$S194" -F "Understood, I have left the file alone.")" || fail "3 did not answer the prompt No"
dump "3 — the prompt answered" "$l194_answered"

# 5. The quit guard.
wait_summaries 10 "$S194" 2 -S -300 >/dev/null || fail "the permission turn never settled"
submit "$S194" "smoke194 third"
wait_for 5 "$S194" -F "esc to interrupt" || fail "the third turn never started"
l194_resume_saved >/dev/null || fail "the pick did not put the saved conversation on screen a third time"
keys "$S194" C-c
l194_guard="$(wait_pane 5 "$S194" -F "1 other conversation still working — ctrl+c again to quit")" ||
	fail "Ctrl+C did not say another conversation still works"
dump "Ctrl+C — the quit guard" "$l194_guard"
tmux has-session -t "$S194" 2>/dev/null || fail "the first Ctrl+C quit with a conversation working"
keys "$S194" C-c
wait_gone 10 "$S194" || fail "the second Ctrl+C did not quit"
tmux kill-session -t "$S194" 2>/dev/null
# Each conversation kept to its own file: the first's three messages in one,
# the third written by the quit while it was parked, and none in the saved one.
l194_files="$(grep -rlF "smoke194 first" "$SMOKE_SESSIONS")"
expect_eq "$(printf '%s\n' "$l194_files" | grep -c .)" "1" "the first conversation's messages are not in exactly one file"
for l194_msg in "permission demo please" "smoke194 third"; do
	grep -qF "$l194_msg" "$l194_files" 2>/dev/null ||
		fail "the first conversation's file lacks \"$l194_msg\""
done
expect_lacks "$(cat "$DAY194/rollout-2026-12-01T09-00-00-19419419.jsonl")" -E 'smoke194 (first|third)|permission demo' \
	"the saved conversation's file took another conversation's messages"
note "switch away from a working conversation and back"
