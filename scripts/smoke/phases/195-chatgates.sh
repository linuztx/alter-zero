#!/usr/bin/env bash
# Phase 195 — a queued turn in a parked chat asks for permission
#
# Hold a shell turn until the other chat owns the screen. The first queued
# user turn must finish out of focus, the next must block on Phase 55's
# interactive gate, not auto-answer as a headless run. Watch that transition
# in the open center, use the foreground composer, then return and decline.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S195="${S}_chatgates"
G195_QUESTION='Do you want to create hello.py?'
G195_NEEDS='● sh \.\./gate +Needs input'

# Neither the barrier nor its release lives in the checkout. Release the
# waiter on early exit too, including when SMOKE_KEEP keeps the fixture.
cat >"$SMOKE_HOME/gate" <<'SH'
touch ../started
while [ -f ../hold ]; do sleep 0.1; done
printf 'gate released'
SH
touch "$SMOKE_HOME/hold"
smoke_on_exit 'rm -f "$SMOKE_HOME/hold"'
launch -c "$(work_dir)" "$S195" 140 46 "env ALTER_ZERO_CHUNK_DELAY_MS=2 $APP_ABS"
submit "$S195" '!sh ../gate'
poll 5 test -f "$SMOKE_HOME/started" || fail "the shell gate never started"
wait_for 5 "$S195" -F '⎿  Running…' || fail "the shell turn is not running"

# Enter behind a shell queues a user turn; Tab queues a separate second
# turn (docs/input/queue.md). Neither should be in history yet.
submit "$S195" 'maple table'
type_text "$S195" 'maple permission'
wait_for 5 "$S195" -xF '❯ maple permission' || fail "the second draft never appeared"
keys "$S195" Tab
queued="$(wait_pane 5 "$S195" -xF '  ❯ maple permission')" || fail "Tab did not queue the permission demo"
dump "two turns behind the shell gate" "$queued"
expect_has "$queued" -xF '  ❯ maple table' "the table turn was not queued"
maple="$(grep -lF 'sh ../gate' "$SMOKE_SESSIONS"/*/*/*/rollout-*.jsonl)"
expect_ne "$maple" '' "the shell turn has no recording"
expect_file_lacks "$maple" -F 'maple' "a queued message committed before release"

keys "$S195" Left
wait_for 5 "$S195" -F 'Working 1' || fail "the shell's center did not open"
keys "$S195" n
wait_for 5 "$S195" -E "$FOOTER_RE" || fail "n did not open a fresh composer"
keys "$S195" Left
working="$(wait_pane 5 "$S195" -E '● sh \.\./gate +Working')" || fail "the parked shell is not Working"
dump "new chat's center before release" "$working"
expect_has "$working" -E '› ○ Main +Ready' "the new chat is not the ready Main"

# No keystroke or refocus to drive the hidden queue or refresh its row.
rm "$SMOKE_HOME/hold"
needs="$(wait_pane 15 "$S195" -E "$G195_NEEDS")" || fail "the parked chat never changed from Working to Needs input"
dump "the queued write asks out of focus" "$needs"
expect_has "$needs" -F 'Needs you 1' "the pending approval was not counted"
expect_has "$needs" -F 'Working 0' "Working took precedence over an approval"
expect_has "$needs" -E '› ○ Main +Ready' "the parked approval stole the selection"
expect_lacks "$needs" -F "$G195_QUESTION" "the prompt displaced the foreground center"
expect_file_has "$maple" -F '"text":"maple table"' "the first queued turn never dispatched"
expect_file_has "$maple" -F "$SETTLED_REPLY" "the table did not finish while parked"
expect_file_has "$maple" -F '"text":"maple permission"' "the second queued turn never dispatched"
expect_file_lacks "$maple" -F 'hello.py' "the parked write resolved without an answer"

# The other composer still accepts input while the parked backend waits.
keys "$S195" Escape
wait_for 5 "$S195" -E "$FOOTER_RE" || fail "Esc did not return to the new composer"
submit "$S195" '!echo cobalt'
other="$(wait_pane 5 "$S195" -F '⎿  cobalt')" || fail "the foreground command could not run past the parked approval"
dump "the foreground chat can still work" "$other"
expect_lacks "$other" -E 'maple|hello\.py|gate released' "the parked conversation leaked into the foreground"
# A failed command and a pending request share the attention filter, not
# their marks. Both statuses must survive the selection moving between them.
submit "$S195" '!exit 3'
wait_for 5 "$S195" -F 'exit status: 3' || fail "the command did not fail"
keys "$S195" Left
wait_for 5 "$S195" -E "$G195_NEEDS" || fail "foreground input answered the parked approval"
keys "$S195" Tab
attention="$(wait_pane 5 "$S195" -E '› ! Main · echo cobalt +Error')" || fail "the failed chat is not marked as an error"
dump "an error and a request both need attention" "$attention"
expect_has "$attention" -F 'Needs you 2' "the failed chat and pending approval should both need attention"
expect_has "$attention" -E "$G195_NEEDS" "the pending request lost its mark"
keys "$S195" Down Enter
prompt="$(wait_pane 5 "$S195" -S -80 -- -F "$G195_QUESTION")" || fail "switching back did not show the pending approval"
dump "↓ Enter — the original write still waiting" "$prompt"
expect_has "$prompt" -xF '❯ maple permission' "the prompt is not on the queued turn"
expect_has "$prompt" -F '● Write(hello.py)' "the pending call was not rebuilt"
expect_has "$prompt" -F '❯ 1. Yes' "opening the chat consumed the approval"
expect_lacks "$prompt" -F 'cobalt' "the foreground command leaked into the prompt"

keys "$S195" 3
done195="$(wait_summaries 10 "$S195" 2 -S -80)" || fail "the declined turn did not settle"
dump "No — the parked backend continued" "$done195"
expect_has "$done195" -F 'User rejected write to hello.py' "the rejection did not reach the waiting call"
expect_has "$done195" -F 'left the file alone' "the backend did not continue after rejection"
expect_lacks "$done195" -F "$G195_QUESTION" "the answered approval stayed open"
wait_file 5 "$maple" -F 'left the file alone' || fail "the continuation was not saved to the original chat"
expect_file_lacks "$maple" -F 'cobalt' "the foreground command reached the parked recording"
