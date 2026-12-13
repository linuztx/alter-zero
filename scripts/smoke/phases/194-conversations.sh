#!/usr/bin/env bash
# Phase 194 — switching conversations while one works
#
# The agent command center lists the conversations the process holds, and
# Enter shows one while the one left keeps working
# (docs/sessions/background-conversations.md). In order:
#   1. mid-turn, ← then n starts a new conversation and shows it; the one
#      left keeps working, and a toast says so;
#   2. its turn ends in the background: a toast says it finished, and its
#      row reads Ready;
#   3. Enter on its row switches back to it, its turn whole on screen, and
#      the empty conversation left behind closes;
#   4. a permission prompt in a background conversation waits there: a toast
#      says it needs you, its row lists under Needs you with what it asks,
#      and showing it shows the prompt;
#   5. quitting while another conversation works asks first: the safe
#      answer stays, Stop and quit exits.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S194="${S}_conversations"
C194_TITLE="Agent command center"
C194_EXPLORE="explore the wrap code"
C194_WRITE="write with permission"
C194_AGENTS="call background agents for the weather"

# Whether the page has closed; whether the quit confirmation has.
c194_closed() { lacks "$(pane "$S194")" -F "$C194_TITLE"; }
c194_unasked() { lacks "$(pane "$S194")" -F "Quit and stop"; }

# The permission phases' launch: a 2.5s pre-stream pause is the window the
# mid-turn keys land in.
launch "$S194" 100 40 "$APP_PERM"

# 1. Mid-turn, ← and n: a new conversation, the first one working on.
submit "$S194" "$C194_EXPLORE"
wait_for 5 "$S194" -F "esc to interrupt" || fail "the first turn never started"
keys "$S194" Left
c194_page="$(wait_pane 5 "$S194" -E '^  ❯ ● main +Working')" || fail "← mid-turn did not open the page on main, working"
dump "← mid-turn" "$c194_page"
type_text "$S194" "n"
c194_new="$(wait_pane 5 "$S194" -F "\"$C194_EXPLORE\" continues in the background")" ||
	fail "n did not leave the working conversation with a toast"
dump "n — a new conversation" "$c194_new"
expect_lacks "$c194_new" -F "$C194_TITLE" "n left the page open"
expect_lacks "$c194_new" -F "❯ $C194_EXPLORE" "the new conversation shows the first one's message"

# 2. The first conversation's turn ends in the background.
c194_done="$(wait_pane 30 "$S194" -F "\"$C194_EXPLORE\" finished")" || fail "the background turn's end raised no toast"
dump "the background turn finished" "$c194_done"
keys "$S194" Left
c194_ready="$(wait_pane 5 "$S194" -E "^    ◯ $C194_EXPLORE +Ready")" || fail "the finished conversation's row does not read Ready"
dump "← — the finished conversation" "$c194_ready"
expect_has "$c194_ready" -E '^   All 2   Needs you 0   Working 0   Ready 2   Inactive 0$' "the tabs do not count two ready conversations"

# 3. Enter on its row: back to it, whole; the empty one left behind closes.
keys "$S194" Down
c194_pick="$(wait_pane 5 "$S194" -E "^  ❯ ◯ $C194_EXPLORE")" || fail "↓ did not highlight the other conversation"
expect_has "$c194_pick" -F "Enter to switch" "the conversation's hint does not say Enter switches to it"
keys "$S194" Enter
c194_back="$(wait_summaries 10 "$S194" 1 -S -300)" || fail "Enter did not show the first conversation's finished turn"
dump "Enter — back to the first conversation" "$c194_back"
expect_has "$c194_back" -F "❯ $C194_EXPLORE" "the conversation shown is not the first one"
expect_lacks "$(pane "$S194")" -F "$C194_TITLE" "Enter left the page open"
keys "$S194" Left
c194_alone="$(wait_pane 5 "$S194" -F "$C194_TITLE")" || fail "← did not reopen the page"
dump "← — the empty conversation closed" "$c194_alone"
expect_has "$c194_alone" -E '^   All 1   Needs you 0   Working 0   Ready 1   Inactive 0$' "the empty conversation left behind did not close"

# 4. A prompt in the background waits there. Start a conversation, ask for a
# write, and switch away inside the pause before the prompt opens.
type_text "$S194" "n"
poll 5 c194_closed || fail "n did not start a conversation"
submit "$S194" "$C194_WRITE"
wait_for 5 "$S194" -F "esc to interrupt" || fail "the write's turn never started"
keys "$S194" Left
wait_for 5 "$S194" -E '^  ❯ ● main +Working' || fail "← did not open the page on the working conversation"
keys "$S194" End
wait_for 5 "$S194" -E "^  ❯ ◯ $C194_EXPLORE" || fail "End did not highlight the first conversation"
keys "$S194" Enter
wait_for 5 "$S194" -F "\"$C194_WRITE\" continues in the background" ||
	fail "switching away from the working conversation raised no toast"
c194_needs="$(wait_pane 10 "$S194" -F "\"$C194_WRITE\" needs you")" || fail "the background prompt raised no toast"
dump "a prompt in the background" "$c194_needs"
expect_lacks "$c194_needs" -F "❯ 1. Yes" "the background prompt opened over the conversation on screen"
keys "$S194" Left
c194_listed="$(wait_pane 5 "$S194" -E "^    ◯ $C194_WRITE +Needs you")" || fail "the waiting conversation does not read Needs you"
dump "← — Needs you" "$c194_listed"
expect_has "$c194_listed" -E '^   All 2   Needs you 1   Working 0   Ready 1   Inactive 0$' "the tabs do not count the waiting conversation under Needs you"
keys "$S194" End
c194_detail="$(wait_pane 5 "$S194" -E "^  ❯ ◯ $C194_WRITE")" || fail "End did not highlight the waiting conversation"
expect_has "$c194_detail" -F "Create file: hello.py" "the waiting conversation's detail does not say what it asks"
keys "$S194" Enter
c194_prompt="$(wait_pane 5 "$S194" -F "❯ 1. Yes")" || fail "showing the waiting conversation did not show its prompt"
dump "Enter — the prompt" "$c194_prompt"
expect_has "$c194_prompt" -F "Create file" "the prompt shown is not the write's"
type_text "$S194" "3"
wait_for 10 "$S194" -F "I have left the file alone" || fail "the prompt's answer did not reach the turn that asked"

# 5. Quitting while another conversation works asks first.
submit "$S194" "$C194_AGENTS"
wait_for 5 "$S194" -F "esc to interrupt" || fail "the agents' turn never started"
keys "$S194" Left
wait_for 5 "$S194" -E '^  ❯ ● main +Working' || fail "← did not open the page on the working conversation"
keys "$S194" End
wait_for 5 "$S194" -E "^  ❯ ◯ $C194_EXPLORE" || fail "End did not highlight the first conversation"
keys "$S194" Enter
wait_for 5 "$S194" -F "\"$C194_WRITE\" continues in the background" ||
	fail "switching away from the agents' conversation raised no toast"
type_text "$S194" "/quit"
sleep "$SMOKE_TYPE_SETTLE"
keys "$S194" Enter
c194_quit="$(wait_pane 5 "$S194" -F "Quit and stop 1 running conversation?")" || fail "/quit did not ask while a conversation runs"
dump "/quit — the confirmation" "$c194_quit"
expect_has "$c194_quit" -E '^  ❯ 1\. Stay in Alter Zero' "the safe answer is not first and highlighted"
expect_has "$c194_quit" -F "2. Stop and quit" "the confirmation lacks Stop and quit"
keys "$S194" Enter
poll 5 c194_unasked || fail "Stay did not close the confirmation"
type_text "$S194" "/quit"
sleep "$SMOKE_TYPE_SETTLE"
keys "$S194" Enter
wait_for 5 "$S194" -F "Quit and stop 1 running conversation?" || fail "/quit did not ask again"
type_text "$S194" "2"
wait_gone 10 "$S194" || fail "Stop and quit did not exit"
tmux kill-session -t "$S194" 2>/dev/null
