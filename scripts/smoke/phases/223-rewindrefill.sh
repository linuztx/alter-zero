#!/usr/bin/env bash
# Phase 223 — a rewind of a long conversation paints the screen first

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# A rewind purges the terminal and writes the conversation again
# (docs/architecture/scrollback-refill.md). All of it used to be rendered and
# written before the first row of the screen, so a long one froze the app for
# seconds over ssh. The screen goes out first now, in a frame of its own, and
# the scrollback behind it is filled in between the frames that follow.
#
# What only a real terminal can say: that frame holds the screen and no more,
# and the scrollback ends up whole — every row once and in order, nothing of
# the rewound exchange among them — also when a message is sent before the
# rows are in, and when the app is quit before they are. SSH_CONNECTION
# paces the refill to a line's speed, so it is still going on when the keys
# below land.
EXCHANGES=150
WORK223="$(work_dir refill)"
RECORDED="$SMOKE_TMP/recorded.jsonl"
python3 - "$RECORDED" "$WORK223" "$EXCHANGES" <<'PY'
import json, sys

path, cwd, exchanges = sys.argv[1], sys.argv[2], int(sys.argv[3])
with open(path, "w") as out:
    def record(kind, payload):
        stamp = "2026-12-30T10:00:00.000Z"
        out.write(json.dumps({"timestamp": stamp, "type": kind, "payload": payload}) + "\n")

    record("session_meta", {
        "id": "smoke-223", "timestamp": "2026-12-30T10:00:00.000Z", "cwd": cwd,
        "model": "dummy_model_name", "originator": "alter-zero", "version": "0.26.0",
    })
    for n in range(1, exchanges + 1):
        said = "\n".join(f"- answer {n:03d}.{line} in `code` and **bold**" for line in range(1, 7))
        for role, text in (("user", f"question {n:03d}"), ("assistant", said)):
            record("message", {"role": role, "text": text, "timestamp": "10:00 AM"})
PY

# open_recorded SESSION [AFTER] — the app on a copy of that conversation of
# its own, with AFTER for the shell to run once it has quit.
open_recorded() {
	local sess="$1" day="$SMOKE_TMP/$1/2026/12/30"
	mkdir -p "$day"
	cp "$RECORDED" "$day/rollout-2026-12-30T10-00-00-22222222.jsonl"
	launch -c "$WORK223" "$sess" 80 24 "env SSH_CONNECTION='198.51.100.7 52144 203.0.113.10 22' $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$SMOKE_TMP/$sess $BIN_ABS --continue${2:-}"
	wait_for 20 "$sess" -F "answer $EXCHANGES.6" || fail "the recorded conversation never opened in $sess"
}
# rewind SESSION KEY… — Esc Esc to the last message, then the keys given, all
# at once.
rewind() {
	local sess="$1"
	shift
	keys "$sess" Escape
	wait_for 10 "$sess" -F "esc again to edit previous message" || fail "Esc never armed the rewind in $sess"
	keys "$sess" Escape
	wait_for 10 "$sess" -F "enter to edit message" || fail "Esc Esc never opened the preview in $sess"
	keys "$sess" "$@"
}
# marks — the exchanges' rows in the text on stdin, one a line, in order.
marks() { grep -oE '(question [0-9]{3}|answer [0-9]{3}\.[0-9])'; }
# said LAST — what those are for the first LAST exchanges.
said() {
	local n line
	for n in $(seq -f '%03g' 1 "$1"); do
		echo "question $n"
		for line in 1 2 3 4 5 6; do echo "answer $n.$line"; done
	done
}
# expect_whole SESSION EXPECTED WHAT — the screen and the scrollback come to
# hold exactly the rows EXPECTED.
whole() { [ "$(pane "$1" -S - | marks)" = "$2" ]; }
expect_whole() {
	poll 20 whole "$1" "$2" && return
	diff <(printf '%s\n' "$2") <(pane "$1" -S - | marks) | head -5
	fail "$3"
}

# 1. The rewind's own frame, and what the scrollback holds after it.
S223="${S}_rewound"
RAW223="$SMOKE_TMP/rewind.raw"
open_recorded "$S223"
tmux pipe-pane -t "$S223" -o "cat > '$RAW223'"
rewind "$S223" Enter
wait_for 10 "$S223" -E "^❯ question $EXCHANGES" || fail "the rewound message never came back to the composer"
type_text "$S223" " and more"
wait_for 10 "$S223" -E "^❯ question $EXCHANGES and more" || fail "what was typed behind the rewind was lost"
rewound="$(said $((EXCHANGES - 1)))"$'\n'"question $EXCHANGES"
expect_whole "$S223" "$rewound" "the scrollback never held the rewound conversation, whole and in order"
tmux pipe-pane -t "$S223"
dump "after the rewind" "$(pane "$S223")"
python3 - "$RAW223" "$EXCHANGES" <<'PY' || fail "the rewind's first frame was not the screen alone"
import re, sys

raw, last = open(sys.argv[1], encoding="utf-8", errors="replace").read(), int(sys.argv[2])
frames = [re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", frame)
          for frame in raw[raw.rfind("\x1b[3J"):].split("\x1b[?2026l")]
first, later = frames[0], frames[1:]
asked = [int(n) for n in re.findall(r"question (\d{3})", first)]
print(f"==== the rewind's frame: {len(first)} characters, questions {asked}; {len(later)} frames after it ====")
assert asked[-2:] == [last - 1, last], "the screen's end is not in it"
assert min(asked) > last - 10, "it holds more of the conversation than the screen"
assert sum("question 001" in frame for frame in later) == 1, "the oldest rows came once, after it"
PY
tmux kill-session -t "$S223" 2>/dev/null

# 2. The rewound message sent again at once: it is committed under rows that
# are still going in, and lands under the last of them.
S223B="${S}_resent"
open_recorded "$S223B"
rewind "$S223B" Enter Enter
expect_whole "$S223B" "$rewound" "a message sent over an unfinished refill broke the scrollback"
dump "a message sent straight after the rewind" "$(pane "$S223B")"
expect_has "$(pane "$S223B" -S -)" -E "^❯ question $EXCHANGES" "the message sent again was never committed"
tmux kill-session -t "$S223B" 2>/dev/null

# 3. Ctrl+C clears the recalled message, the second quits: the shell gets the
# whole conversation, though next to none of it had been written. (The box is
# left as the rewind's frame painted it: no other was drawn.)
S223C="${S}_quit"
open_recorded "$S223C" "; echo gone; sleep 60"
rewind "$S223C" Enter C-c C-c
wait_for 20 "$S223C" -E "^gone" || fail "the app never quit"
dump "after quitting straight after the rewind" "$(pane "$S223C")"
expect_whole "$S223C" "$rewound" "quitting before the refill was done lost rows of the conversation"
tmux kill-session -t "$S223C" 2>/dev/null
