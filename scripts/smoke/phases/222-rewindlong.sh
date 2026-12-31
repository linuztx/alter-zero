#!/usr/bin/env bash
# Phase 222 — A rewind shows the end of the conversation at once, and resets the files behind it

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# What a rewind costs (docs/input/backtrack.md). Rewinding purges the
# terminal's scrollback and writes the conversation again, a megabyte or more
# of a long one, which over SSH the user watched arrive. Two parts:
#   (a) a conversation of 40 exchanges, resumed and rewound to the last one:
#       the first frame written holds the end of the conversation and little
#       else, the second all of it; what the terminal is left with is every
#       kept exchange once, in order, and nothing of the dropped one; and the
#       next Esc-Esc opens the preview on the message that is now the last;
#   (b) with checkpoints on (docs/sessions/checkpoint.md), a git that takes
#       its time over the reset keeps nobody waiting for the screen, and a
#       command sent before it is done runs on the files it leaves.
S222="${S}_rewindlong"
RW_DIR="$(work_dir rewindlong)"
RW_SESSIONS="$(mktemp -d "$SMOKE_TMP/rewindlong-sessions.XXXXXX")"
mkdir -p "$RW_SESSIONS/2026/07/23"
python3 - "$RW_SESSIONS/2026/07/23/rollout-2026-07-23T10-00-00-22222222.jsonl" "$RW_DIR" <<'PY'
import json, sys

path, cwd = sys.argv[1], sys.argv[2]
stamp = "2026-07-23T10:00:00.000Z"


def record(kind, payload):
    return json.dumps({"timestamp": stamp, "type": kind, "payload": payload})


def message(role, text):
    return record("message", {"role": role, "text": text, "timestamp": "10:00 AM"})


lines = [record("session_meta", {
    "id": "smoke-222", "timestamp": stamp, "cwd": cwd,
    "model": "dummy_model_name", "originator": "alter-zero", "version": "0.1.0",
})]
for n in range(1, 41):
    code = "\n".join(f"let step_{n}_{at} = run({at}, \"part {at}\")?;" for at in range(1, 9))
    lines += [
        message("user", f"question {n:02}"),
        message("assistant", f"Here it is:\n\n```rust\n{code}\n```\n\nAnswer {n:02} ends."),
    ]
with open(path, "w") as rollout:
    rollout.write("\n".join(lines) + "\n")
PY
launch -c "$RW_DIR" -w "Answer 40 ends" "$S222" 80 24 "env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$RW_SESSIONS ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN_ABS --continue"
wait_for 5 "$S222" -F "dummy_model_name" ||
	fail "the resumed session never reached its composer"
keys "$S222" Escape
wait_for 5 "$S222" -F "esc again to edit previous message" ||
	fail "the first Esc did not arm the rewind"
keys "$S222" Escape
wait_for 5 "$S222" -F "enter to edit message" ||
	fail "the second Esc did not open the preview"

RAW222="$SMOKE_TMP/rewindlong.raw"
tmux pipe-pane -t "$S222" -o "cat > $RAW222"
keys "$S222" Enter
rewound="$(wait_settled 10 "$S222" -E '^❯ question 40')"
tmux pipe-pane -t "$S222"
note "Enter — the conversation ends on answer 39, question 40 back in the box"
printf '%s\n' "$rewound"
expect_has "$rewound" -F "Answer 39 ends." "the rewound screen does not end on the last kept exchange"
expect_lacks "$rewound" -F "Answer 40 ends." "the dropped exchange is still on screen"

# The frames that purged: how long each is, and what the first one holds.
frames="$(python3 - "$RAW222" <<'PY'
import re, sys

raw = open(sys.argv[1], "rb").read()
frames = re.findall(rb"\x1b\[\?2026h(.*?)\x1b\[\?2026l", raw, re.S)
purges = [frame for frame in frames if b"\x1b[3J" in frame]
print("purges", len(purges))
if len(purges) == 2:
    end, whole = purges
    print("end first", len(end) * 4 < len(whole))
    print("end shown", b"Answer 39 ends." in end and b"question 40" in end)
    print("whole behind", b"Answer 01 ends." in whole and b"Answer 01 ends." not in end)
PY
)"
note "the frames the rewind wrote"
printf '%s\n' "$frames"
expect_eq "$frames" "purges 2
end first True
end shown True
whole behind True" "the end of the conversation did not go out as a short frame of its own ahead of the rebuild"

# Every kept exchange once, in order; the dropped one's answer nowhere.
scrollback="$(tmux capture-pane -t "$S222" -p -S -)"
expect_eq "$(printf '%s\n' "$scrollback" | grep -oE 'Answer [0-9]+ ends' | grep -oE '[0-9]+' | tr '\n' ' ')" \
	"$(seq -f '%02g' 1 39 | tr '\n' ' ')" "the scrollback is not the kept exchanges, each once and in order"
expect_eq "$(printf '%s\n' "$scrollback" | grep -cE '^❯ question 01')" 1 "the first message is not in the scrollback once"

# The next preview opens on what is now the last message.
keys "$S222" C-u
wait_for 5 "$S222" -E '^❯ *$' || fail "Ctrl+U did not empty the box"
keys "$S222" Escape
wait_for 5 "$S222" -F "esc again to edit previous message" ||
	fail "Esc did not arm a second rewind"
keys "$S222" Escape
again="$(wait_pane 5 "$S222" -F "enter to edit message")"
note "Esc Esc again — the preview on the kept conversation"
printf '%s\n' "$again"
expect_has "$again" -F "question 39" "the second preview does not open on the last kept message"
expect_lacks "$again" -F "question 40" "the second preview still holds the dropped message"
keys "$S222" Enter
wait_for 10 "$S222" -E '^❯ question 39' ||
	fail "the second rewind did not bring question 39 back"
expect_has "$(pane "$S222")" -F "Answer 38 ends." "the second rewind does not end on answer 38"
tmux kill-session -t "$S222" 2>/dev/null

# ---- Part B: the files are reset behind the screen ----
S222B="${S}_rewindtree"
TREE_DIR="$(work_dir rewindtree)"
CK_DIR="$(mktemp -d "$SMOKE_TMP/rewindtree-ck.XXXXXX")"
SHIM_DIR="$(mktemp -d "$SMOKE_TMP/rewindtree-bin.XXXXXX")"
GO="$SHIM_DIR/go"
BEGUN="$SHIM_DIR/begun"
printf 'pristine\n' >"$TREE_DIR/file.txt"
# A git whose `reset` waits for the phase to let it go on.
cat >"$SHIM_DIR/git" <<SH_GIT
#!/bin/sh
case " \$* " in
*" reset "*)
	: >"$BEGUN"
	tries=0
	while [ ! -e "$GO" ] && [ "\$tries" -lt 200 ]; do
		sleep 0.05
		tries=\$((tries + 1))
	done
	;;
esac
exec "$(command -v git)" "\$@"
SH_GIT
chmod +x "$SHIM_DIR/git"
launch -c "$TREE_DIR" "$S222B" 80 24 "env $CFG_ENV PATH=$SHIM_DIR:$PATH ALTER_ZERO_CHECKPOINTS=1 ALTER_ZERO_CHECKPOINTS_DIR=$CK_DIR ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN_ABS"
submit "$S222B" "$USER_MSG"
wait_for 20.1 "$S222B" -S -40 -- -E "$SUMMARY_RE" ||
	fail "the first turn never settled"
submit "$S222B" "!echo mutated > file.txt; echo written"
wait_file 10 "$TREE_DIR/file.txt" -F mutated ||
	fail "the ! command did not change the file"
wait_settled 10 "$S222B" -F "written" >/dev/null ||
	fail "the ! command never settled"
keys "$S222B" Escape
wait_for 5 "$S222B" -F "esc again to edit previous message" ||
	fail "the first Esc did not arm the rewind"
keys "$S222B" Escape
wait_for 5 "$S222B" -F "enter to edit message" ||
	fail "the second Esc did not open the preview"
keys "$S222B" Enter
ahead="$(wait_pane 5 "$S222B" -F "dummy_model_name")"
poll 5 test -e "$BEGUN" || fail "the rewind never began to reset the files"
held="$(cat "$TREE_DIR/file.txt")"
note "Enter — the conversation is back while git still holds the files ('$held')"
printf '%s\n' "$ahead"
expect_eq "$held" "mutated" "the reset was over before the phase let it go on"
expect_has "$ahead" -F "dummy_model_name" "the conversation waited for git to reset the files"
expect_lacks "$ahead" -F "written" "the rewound screen still shows the dropped command"
# The box takes keys meanwhile, and a command sent now waits for the files.
keys "$S222B" C-u
type_text "$S222B" "!cat file.txt"
wait_for 5 "$S222B" -F "cat file.txt" ||
	fail "the box did not take keys while the files were being reset"
keys "$S222B" Enter
: >"$GO"
read_back="$(wait_pane 10 "$S222B" -E '⎿ +(pristine|mutated)')"
note "!cat file.txt, sent before the reset was over"
printf '%s\n' "$read_back"
expect_has "$read_back" -E '⎿ +pristine' "a command sent behind a rewind ran on files not yet reset"
expect_has "$read_back" -F "Reset files to the checkpoint for that message" "the reset was not said to be done"
tmux kill-session -t "$S222B" 2>/dev/null
