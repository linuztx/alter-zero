#!/usr/bin/env bash
# Phase 180 — one conversation, one alter-zero: a second one shows it read-only under the open-elsewhere notice
#
# A conversation is recorded to one rollout file, and only one process may
# write it (docs/sessions/session-lock.md). Before the lock, a second
# alter-zero's `--continue` opened the conversation a first one was running
# and both appended to the same file. Instance A runs a conversation;
# instance B's `--continue` opens the same one and must show it READ-ONLY:
# the transcript repainted, the open-elsewhere notice in the composer's seat.
# Then:
#   1. keys and a bracketed paste on the notice never reach the draft under
#      it, and `r` while A still runs keeps the notice up under a toast;
#   2. a headless `-p -c` is refused, exit 1, naming the conversation by the
#      id `--resume` takes, and leaves the file alone;
#   3. A quits, and B's `r` takes the conversation: the composer comes back
#      empty, and B's next turn appends to the SAME file;
#   4. instance C, opening it while B holds it, forks with `f`: its next turn
#      records a file of its own, which the original never sees, and whose
#      meta names the original by id (docs/sessions/fork.md);
#   5. instance D's Esc opens the /resume picker and Esc again comes back to
#      the notice; `q` quits printing no resume hint, as it recorded nothing;
#   6. instance E's `n` leaves the conversation to its holder for a new one:
#      the transcript goes with the notice, the composer comes back, and E's
#      next turn records a file of its own, which neither other file sees;
#   7. instance G forks a conversation with a pasted picture that F holds:
#      the fork's file names a picture of its own in G's paste folder, which
#      outlives the holder's file (each conversation deletes the pictures its
#      rewinds let go of, so the two must never share one).

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S180A="${S}_heldA"
S180B="${S}_heldB"
S180C="${S}_heldC"
S180D="${S}_heldD"
S180E="${S}_heldE"
S180F="${S}_heldF"
S180G="${S}_heldG"
O180_TITLE="This conversation is open in another app"
O180_MESSAGE="Close it there and press R to continue here."
O180_HINT="r retry · f fork · n new chat · esc other chats · q quit"
O180_STILL="Still open in another app"
O180_FORKED="Forked into a new conversation"

# The notice is gone from the screen.
o180_notice_gone() { ! pane_has "$1" -F "$O180_TITLE"; }
# The rollout files recorded so far.
o180_rollouts() { find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | sort; }
# Exactly $1 rollout files exist.
o180_rollouts_are() { [ "$(o180_rollouts | wc -l | tr -d ' ')" = "$1" ]; }

# A: a conversation of its own, held from its first record.
launch "$S180A" 80 24
submit "$S180A" "$USER_MSG"
wait_summaries 20.1 "$S180A" 1 -S -40 >/dev/null
o180_rollout="$(o180_rollouts | head -1)"
# Its id, as `--resume` takes it: the file name after `rollout-{stamp}-`.
o180_name="$(basename "$o180_rollout" .jsonl)"
O180_REFUSAL="This conversation is open in another app (session ${o180_name:28}). Close it there and try again."

# B: --continue opens A's conversation, read-only.
launch -w "$O180_TITLE" "$S180B" 80 24 "$APP --continue"
o180_held="$(wait_pane 5 "$S180B" -S -40 -- -F "$O180_HINT")"
note "B's --continue on the conversation A runs (read-only, the notice)"
printf '%s\n' "$o180_held"

# 1. What is typed or pasted goes nowhere, and r while A runs keeps it.
type_text "$S180B" "zzz typed"
tmux set-buffer -- "pasted on the notice"
tmux paste-buffer -p -t "$S180B"
keys "$S180B" r
o180_still="$(wait_pane 5 "$S180B" -S -40 -- -F "$O180_STILL")"
note "B's r while A still holds the conversation"
printf '%s\n' "$o180_still"

# 2. A headless run has no one to press R: refused, the file untouched.
o180_sum_before="$(cksum <"$o180_rollout")"
o180_headless="$(env $CFG_ENV_NOHIST ALTER_ZERO_DUMMY=1 "$BIN" -p -c "sneaking in" 2>&1 </dev/null)"
o180_headless_exit=$?
o180_sum_after="$(cksum <"$o180_rollout")"
note "headless -p -c on the held conversation → '$o180_headless' (exit $o180_headless_exit)"

# 3. A quits; B's r takes the conversation and extends the same file.
keys "$S180A" C-c
wait_gone 5 "$S180A" || fail "instance A never quit"
keys "$S180B" r
poll 5 o180_notice_gone "$S180B" || fail "B's r never took the conversation once A quit"
o180_taken="$(pane "$S180B" -S -40)"
note "B's r after A quit (the composer back)"
printf '%s\n' "$o180_taken"
submit "$S180B" "again please"
wait_summaries 20.1 "$S180B" 2 -S -60 >/dev/null
wait_file 5 "$o180_rollout" -F "again please" ||
	fail "B's turn after taking the conversation never reached its rollout"
o180_files_after_take="$(o180_rollouts | wc -l | tr -d ' ')"

# 4. C opens it while B holds it, and forks.
launch -w "$O180_TITLE" "$S180C" 80 24 "$APP --continue"
keys "$S180C" f
o180_forked="$(wait_pane 5 "$S180C" -S -60 -- -F "$O180_FORKED")"
note "C's f (a fork of B's conversation)"
printf '%s\n' "$o180_forked"
submit "$S180C" "a fork of its own"
wait_summaries 20.1 "$S180C" 3 -S -80 >/dev/null
poll 5 o180_rollouts_are 2 || fail "the fork never recorded a file of its own"
o180_fork_file="$(o180_rollouts | grep -vxF "$o180_rollout" | head -1)"
wait_file 5 "${o180_fork_file:-/nonexistent}" -F "a fork of its own" ||
	fail "C's turn after the fork never reached the fork's file"

# 5. D: Esc opens the picker over the notice, Esc comes back, q quits.
tmux new-session -d -s "$S180D" -x 80 -y 24 "$APP --continue; echo D180_EXITED; sleep 60"
wait_for 10 "$S180D" -F "$O180_TITLE" || fail "D never showed the notice"
keys "$S180D" Escape
o180_picker="$(wait_pane 5 "$S180D" -F "Resume a previous session")"
keys "$S180D" Escape
o180_back="$(wait_pane 5 "$S180D" -F "$O180_TITLE")"
keys "$S180D" q
wait_for 5 "$S180D" -F "D180_EXITED" || fail "q on the notice never quit"
o180_quit="$(pane "$S180D" -S -60)"
note "D: the picker from the notice, back, and q"
printf '%s\n' "$o180_quit"

# 6. E opens it while B holds it, and starts a new conversation with n.
launch -w "$O180_TITLE" "$S180E" 80 24 "$APP --continue"
keys "$S180E" n
poll 5 o180_notice_gone "$S180E" || fail "E's n never left the notice"
o180_new="$(pane "$S180E" -S -60)"
note "E's n (a new conversation, the transcript gone)"
printf '%s\n' "$o180_new"
submit "$S180E" "a new one here"
poll 20 o180_rollouts_are 3 || fail "E's new conversation never recorded a file of its own"
o180_new_file="$(o180_rollouts | grep -vxF -e "$o180_rollout" -e "${o180_fork_file:-/nonexistent}" | head -1)"
wait_file 5 "${o180_new_file:-/nonexistent}" -F "a new one here" ||
	fail "E's turn after n never reached its own file"
wait_summaries 20.1 "$S180E" 1 -S -60 >/dev/null

# 7. F holds a conversation with a pasted picture, in a sessions dir of its
#    own so the counts above stay as they are; G forks it.
O180_PIC_SESS="$(mktemp -d "$SMOKE_TMP/o180pics.XXXXXX")"
O180_PIC_DIR="$(mktemp -d "$SMOKE_TMP/o180picdir.XXXXXX")"
O180_PIC_PNG64='iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='
# The holder's paste folder: where its Ctrl+V put the picture.
o180_pic="$SMOKE_CFG/image-cache/o180holder/1.png"
mkdir -p "$O180_PIC_SESS/2026/12/06" "${o180_pic%/*}"
printf '%s' "$O180_PIC_PNG64" | base64 -d >"$o180_pic"
o180_pic_file="$O180_PIC_SESS/2026/12/06/rollout-2026-12-06T10-00-00-180f0000.jsonl"
{
	printf '{"timestamp":"2026-12-06T10:00:00.000Z","type":"session_meta","payload":{"id":"smoke-180f","timestamp":"2026-12-06T10:00:00.000Z","cwd":"%s","model":"dummy_model_name","originator":"alter-zero","version":"0.1.0"}}\n' "$O180_PIC_DIR"
	printf '{"timestamp":"2026-12-06T10:00:01.000Z","type":"message","payload":{"role":"user","text":"[Image #1] what is this","timestamp":"10:00 AM","images":["%s"]}}\n' "$o180_pic"
	printf '{"timestamp":"2026-12-06T10:00:02.000Z","type":"message","payload":{"role":"assistant","text":"A single pixel.","timestamp":"10:00 AM"}}\n'
} >"$o180_pic_file"
O180_PIC_APP="env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$O180_PIC_SESS ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN_ABS --resume 180f0000"
# The fork's file, once its first record is written: the one beside F's.
o180_pic_fork() { find "$O180_PIC_SESS" -type f -name 'rollout-*.jsonl' | grep -vxF "$o180_pic_file" | head -1; }
o180_pic_forked() { [ -n "$(o180_pic_fork)" ] && grep -q '"images"' "$(o180_pic_fork)"; }
launch -c "$O180_PIC_DIR" "$S180F" 80 24 "$O180_PIC_APP"
launch -c "$O180_PIC_DIR" -w "$O180_TITLE" "$S180G" 80 24 "$O180_PIC_APP"
keys "$S180G" f
wait_pane 5 "$S180G" -S -60 -- -F "$O180_FORKED" >/dev/null || fail "G's f never forked F's conversation"
poll 5 o180_pic_forked || fail "the fork never recorded the conversation it copied"
o180_pic_fork_file="$(o180_pic_fork)"
# The picture the fork's message names.
o180_pic_owned="$(grep -o '"images":\["[^"]*"' "${o180_pic_fork_file:-/nonexistent}" | head -1 | sed 's/^"images":\["//; s/"$//')"
note "G's f on F's conversation with a picture: the fork names $o180_pic_owned"
case "$o180_pic_owned" in
"$SMOKE_CFG"/image-cache/*) o180_pic_where="the config home's image-cache" ;;
*) o180_pic_where="elsewhere" ;;
esac
# F's rewind past the message would delete its picture: the fork's stays.
rm -f "$o180_pic"
o180_pic_kept="$(cmp -s "${o180_pic_owned:-/nonexistent}" <(printf '%s' "$O180_PIC_PNG64" | base64 -d) && echo kept || echo lost)"

# Phase 180: the session lock and the open-elsewhere notice.
expect_has "$o180_held" -F "$O180_TITLE" "B's --continue on a conversation A holds showed no open-elsewhere notice"
expect_has "$o180_held" -F "r to retry" "the notice's title row lacks 'r to retry'"
expect_has "$o180_held" -F "$O180_MESSAGE" "the notice lacks its message"
expect_has "$o180_held" -F "$O180_HINT" "the notice lacks its key hint"
expect_has "$o180_held" -F "❯ $USER_MSG" "the read-only conversation's user message was not repainted"
expect_has "$o180_held" -F "$EXPECT_REPLY" "the read-only conversation's reply was not repainted"
expect_eq "$(count_bare_prompts "$o180_held")" "0" "the composer showed under the open-elsewhere notice"
expect_has "$o180_still" -F "$O180_TITLE" "r while A still runs took the notice down"
expect_eq "$o180_headless_exit" "1" "a headless -p -c on a held conversation did not exit 1"
expect_has "$o180_headless" -F "$O180_REFUSAL" "the headless refusal did not say why"
expect_eq "$o180_sum_after" "$o180_sum_before" "the refused headless run changed the rollout"
expect_lacks "$o180_taken" -F "zzz typed" "keys typed on the notice reached the draft"
expect_lacks "$o180_taken" -F "pasted on the notice" "a paste on the notice reached the draft"
expect_ne "$(count_bare_prompts "$o180_taken")" "0" "the composer never came back after B took the conversation"
expect_eq "$o180_files_after_take" "1" "B's turn after taking the conversation started another rollout file"
expect_file_has "${o180_fork_file:-/nonexistent}" -F "$USER_MSG" "the fork's file lacks the conversation it forked"
expect_file_lacks "$o180_rollout" -F "a fork of its own" "the fork's turn reached the original's file"
expect_file_has "${o180_fork_file:-/nonexistent}" -F "\"forked_from\":\"${o180_name:28}\"" "the fork's meta does not name the conversation it forked"
expect_file_lacks "$o180_rollout" -F '"forked_from"' "the original's meta names a conversation it was forked from"
expect_has "$o180_picker" -F "Resume a previous session" "Esc on the notice did not open the /resume picker"
expect_has "$o180_back" -F "$O180_TITLE" "dismissing the picker did not come back to the notice"
expect_lacks "$o180_quit" -F "Resume this session with:" "quitting a read-only conversation printed a resume hint"
expect_lacks "$o180_new" -F "$O180_TITLE" "n left the notice up"
expect_lacks "$o180_new" -F "❯ $USER_MSG" "n left the read-only transcript on screen or in scrollback"
expect_ne "$(count_bare_prompts "$o180_new")" "0" "the composer never came back after n"
expect_file_lacks "${o180_new_file:-/nonexistent}" -F "$USER_MSG" "the new conversation's file carried the read-only transcript"
expect_file_lacks "${o180_new_file:-/nonexistent}" -F '"forked_from"' "n's new conversation names a conversation it was forked from"
expect_file_lacks "$o180_rollout" -F "a new one here" "the new conversation's turn reached the held file"
expect_file_lacks "${o180_fork_file:-/nonexistent}" -F "a new one here" "the new conversation's turn reached the fork's file"
expect_ne "$o180_pic_owned" "" "the fork's file names no picture"
expect_ne "$o180_pic_owned" "$o180_pic" "the fork's message names the holder's own picture file"
expect_eq "$o180_pic_where" "the config home's image-cache" "the fork's picture is not in a paste folder"
expect_ne "${o180_pic_owned%/*}" "${o180_pic%/*}" "the fork's picture is in the holder's paste folder"
expect_eq "$o180_pic_kept" "kept" "the fork lost its picture with the holder's file"
expect_file_has "$o180_pic_file" -F "$o180_pic" "the holder's file no longer names its own picture"
