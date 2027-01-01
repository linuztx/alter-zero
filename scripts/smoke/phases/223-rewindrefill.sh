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
# rows are in, when another rewind comes before they are, when the app is quit,
# and when the screen brings a picture no row can pass under. SSH_CONNECTION
# names a line that isn't there to be looked at, which paces the refill for a
# slow one, so it is still going on when the keys below land.
EXCHANGES=150
WORK223="$(work_dir refill)"
RED_PNG64='iVBORw0KGgoAAAANSUhEUgAAAGQAAAA8CAIAAAAfXYiZAAAAYUlEQVR42u3QQQ0AAAgAoetfWiv4dmwkoCmOFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUvWUwvLB1nqu2gyFwAAAABJRU5ErkJggg=='
printf '%s' "$RED_PNG64" | base64 -d >"$WORK223/shot.png"
# The same conversation three times: plain, and looking at that picture in its
# last exchange or in one far above the screen.
python3 - "$SMOKE_TMP" "$WORK223" "$EXCHANGES" <<'PY'
import json, sys

folder, cwd, exchanges = sys.argv[1], sys.argv[2], int(sys.argv[3])
look = {
    "name": "Read", "args": f"{cwd}/shot.png", "arguments": json.dumps({"path": f"{cwd}/shot.png"}),
    "output": "Read image (PNG, 100x60, 154 B)", "timestamp": "10:00 AM",
    "ok": True, "shell": False, "truncated": False,
}
for name, looking in (("plain", 0), ("pictured", exchanges), ("pictured-above", exchanges // 2)):
    with open(f"{folder}/{name}.jsonl", "w") as out:
        def record(kind, payload):
            stamp = "2026-12-30T10:00:00.000Z"
            out.write(json.dumps({"timestamp": stamp, "type": kind, "payload": payload}) + "\n")

        record("session_meta", {
            "id": "smoke-223", "timestamp": "2026-12-30T10:00:00.000Z", "cwd": cwd,
            "model": "dummy_model_name", "originator": "alter-zero", "version": "0.26.0",
        })
        for n in range(1, exchanges + 1):
            said = "\n".join(f"- answer {n:03d}.{line} in `code` and **bold**" for line in range(1, 7))
            record("message", {"role": "user", "text": f"question {n:03d}", "timestamp": "10:00 AM"})
            if n == looking:
                record("tool", look)
            record("message", {"role": "assistant", "text": said, "timestamp": "10:00 AM"})
PY

# give SESSION CONVERSATION — a copy of it for that session to open.
give() {
	local day="$SMOKE_TMP/$1/2026/12/30"
	mkdir -p "$day"
	cp "$SMOKE_TMP/$2.jsonl" "$day/rollout-2026-12-30T10-00-00-22222222.jsonl"
}
# open_recorded SESSION [AFTER] — the app on the plain one, with AFTER for the
# shell to run once it has quit.
open_recorded() {
	local sess="$1"
	give "$sess" plain
	launch -c "$WORK223" "$sess" 80 24 "env SSH_CONNECTION='198.51.100.7 52144 203.0.113.10 22' $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$SMOKE_TMP/$sess $BIN_ABS --continue${2:-}"
	wait_for 20 "$sess" -F "answer $EXCHANGES.6" || fail "the recorded conversation never opened in $sess"
}
# preview SESSION — Esc Esc to the last message.
preview() {
	local sess="$1"
	keys "$sess" Escape
	wait_for 10 "$sess" -F "esc again to edit previous message" || fail "Esc never armed the rewind in $sess"
	keys "$sess" Escape
	wait_for 10 "$sess" -F "enter to edit message" || fail "Esc Esc never opened the preview in $sess"
}
# rewind SESSION KEY… — a preview, then the keys given, all at once.
rewind() {
	preview "$1"
	keys "$@"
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

# 3. Rewound again before the first one's rows are in: the preview has the
# conversation as it stands now, and the scrollback ends up as the second one
# leaves it, nothing of the first among it. The message the preview is on is
# at the foot of the page, so what comes after it takes an End to see.
S223C="${S}_again"
open_recorded "$S223C"
rewind "$S223C" Enter C-u
preview "$S223C"
expect_has "$(pane "$S223C")" -F "question $((EXCHANGES - 1))" "the second preview is not on what is the last message now"
keys "$S223C" End
wait_for 10 "$S223C" -F "answer $((EXCHANGES - 1)).6" || fail "the second preview never came to its end"
again="$(pane "$S223C")"
dump "the end of the preview straight after the rewind" "$again"
expect_lacks "$again" -F "question $EXCHANGES" "the second preview still has the message the first rewind took back"
keys "$S223C" Enter
expect_whole "$S223C" "$(said $((EXCHANGES - 2)))"$'\n'"question $((EXCHANGES - 1))" "a second rewind over an unfinished refill broke the scrollback"
tmux kill-session -t "$S223C" 2>/dev/null

# 4. Ctrl+C clears the recalled message, the second quits: the shell gets the
# whole conversation, though next to none of it had been written. (The box is
# left as the rewind's frame painted it: no other was drawn.)
S223D="${S}_quit"
open_recorded "$S223D" "; echo gone; sleep 60"
rewind "$S223D" Enter C-c C-c
wait_for 20 "$S223D" -E "^gone" || fail "the app never quit"
dump "after quitting straight after the rewind" "$(pane "$S223D")"
expect_whole "$S223D" "$rewound" "quitting before the refill was done lost rows of the conversation"
tmux kill-session -t "$S223D" 2>/dev/null

# 5. A picture no row can pass under, in a terminal that draws pictures over
# its cells. The scrollback can't be written after the screen then, so the
# screen is rebuilt with all of it. A session's first one turns up when the
# rows above the screen have been left for later already, here among the
# screen's own.
#
# resume_pictured SESSION CONVERSATION KEY… — a fresh session's /resume on it,
# then the keys given, all at once.
resume_pictured() {
	local sess="$1"
	give "$sess" "$2"
	shift 2
	launch -c "$WORK223" "$sess" 80 24 "env ALTER_ZERO_IMAGE_PROTOCOL=iterm2 ALTER_ZERO_IMAGE_CELL_SIZE=5x10 $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$SMOKE_TMP/$sess $BIN_ABS; echo gone; sleep 60"
	tmux pipe-pane -t "$sess" -o "cat > '$SMOKE_TMP/$sess.raw'"
	submit "$sess" "/resume"
	wait_for 10 "$sess" -F "question 001" || fail "/resume never listed the recorded conversation in $sess"
	keys "$sess" "$@"
}
complete="$(said "$EXCHANGES")"
S223E="${S}_pictured"
resume_pictured "$S223E" pictured Enter
expect_whole "$S223E" "$complete" "a session's first picture cost the scrollback the rows above the screen"
expect_has "$(pane "$S223E" -S -)" -F "Alter Zero" "a session's first picture cost the scrollback the banner"
dump "a resumed conversation with a picture drawn over the cells" "$(pane "$S223E")"
tmux kill-session -t "$S223E" 2>/dev/null

# 6. Quitting before that rebuild: it is made on the way out. So it is where
# the picture is further up, and turns up only among the rows left for later:
# none of them are scrolled through the screen's first rows with it.
for pictured in pictured pictured-above; do
	sess="${S}_${pictured//-/_}_quit" raw="$SMOKE_TMP/${S}_${pictured//-/_}_quit.raw"
	resume_pictured "$sess" "$pictured" Enter C-c
	wait_for 20 "$sess" -E "^gone" || fail "the app never quit ($pictured)"
	dump "after quitting straight after the resume ($pictured)" "$(pane "$sess")"
	expect_whole "$sess" "$complete" "quitting before the screen was rebuilt around the picture lost rows of the conversation ($pictured)"
	poll 10 grep -q "^gone" "$raw" || fail "the quit never got into what the app wrote ($pictured)"
	python3 - "$raw" <<'PY' || fail "the picture was not written in one whole rebuild ($pictured)"
import re, sys

raw = open(sys.argv[1], encoding="utf-8", errors="replace").read()
rebuild = raw[raw.rfind("\x1b[3J"):]
assert "1337;File=" in rebuild, "the last rebuild has no picture in it"
assert not re.search(r"\x1b\[\d+;\d+r", rebuild), "rows were scrolled inside margins after it"
PY
	tmux kill-session -t "$sess" 2>/dev/null
done
