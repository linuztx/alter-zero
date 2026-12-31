#!/usr/bin/env bash
# Phase 222 — A rewind shows the end of the conversation at once

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# What a rewind costs (docs/input/backtrack.md). Rewinding purges the
# terminal's scrollback and writes the conversation again, a megabyte or more
# of a long one, which over SSH the user watched arrive.
#   A conversation of 40 exchanges, resumed and rewound to the last one:
#       the first frame written holds the end of the conversation and little
#       else, the second all of it; what the terminal is left with is every
#       kept exchange once, in order, and nothing of the dropped one; and the
#       next Esc-Esc opens the preview on the message that is now the last.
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
