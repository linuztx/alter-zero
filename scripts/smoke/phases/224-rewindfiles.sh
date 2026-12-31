#!/usr/bin/env bash
# Phase 224 — a rewind puts the files back behind the screen

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# With checkpoints on, a rewind resets the working directory too
# (docs/sessions/checkpoint.md *The reset runs behind the screen*): half a
# dozen git commands, which the rewound conversation and the next key both
# waited for. They run on a thread now, and whatever reads the files next
# waits for that instead.
#   (a) a git that takes its time over the reset holds up neither the screen
#       nor the box, and a command sent or a page opened meanwhile reads the
#       files it leaves;
#   (b) a picture is drawn from its file again, so a conversation that shows
#       one the reset puts back shows it as it was.
# Checkpoints are on only in throwaway directories: a reset cleans its own.
# ck_env NAME — the environment of an app that keeps its checkpoints in NAME.
ck_env() {
	echo "env $CFG_ENV_NOHIST ALTER_ZERO_CHECKPOINTS=1 ALTER_ZERO_CHECKPOINTS_DIR=$SMOKE_TMP/$1-checkpoints ALTER_ZERO_SESSIONS_DIR=$SMOKE_TMP/$1-sessions ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS"
}
# say SESSION — send a message, and wait for its turn to end.
say() {
	submit "$1" "$USER_MSG"
	wait_summaries 20 "$1" 1 -S - >/dev/null || fail "the turn never ended in $1"
}
# rewind SESSION — Esc Esc Enter, back to before the last message.
rewind() {
	keys "$1" Escape
	wait_for 10 "$1" -F "esc again to edit previous message" || fail "Esc never armed the rewind in $1"
	keys "$1" Escape
	wait_for 10 "$1" -F "enter to edit message" || fail "Esc Esc never opened the preview in $1"
	keys "$1" Enter
}

# ---- (a) a git that takes its time ----
S224="${S}_heldreset"
WORK224="$(work_dir heldreset)"
SHIM="$SMOKE_TMP/shim"
GO="$SHIM/go"
BEGUN="$SHIM/begun"
mkdir -p "$SHIM"
printf 'pristine\n' >"$WORK224/file.txt"
# Its `reset` waits for the phase to let it go on.
cat >"$SHIM/git" <<SH_GIT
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
chmod +x "$SHIM/git"
launch -c "$WORK224" "$S224" 80 24 "$(ck_env heldreset) ALTER_ZERO_SKILLS_DIR=$WORK224/skills PATH=$SHIM:$PATH $BIN_ABS"
say "$S224"
submit "$S224" "!echo mutated > file.txt; echo written"
wait_file 10 "$WORK224/file.txt" -F mutated || fail "the ! command did not change the file"
wait_settled 10 "$S224" -F "written" >/dev/null || fail "the ! command never settled"
rewind "$S224"
ahead="$(wait_pane 5 "$S224" -E "$FOOTER_RE")"
poll 5 test -e "$BEGUN" || fail "the rewind never began to reset the files"
held="$(cat "$WORK224/file.txt")"
dump "rewound, git still holding the files ('$held')" "$ahead"
expect_eq "$held" "mutated" "the reset was over before the phase let it go on"
expect_has "$ahead" -E "$FOOTER_RE" "the conversation waited for git to reset the files"
expect_lacks "$ahead" -F "written" "the rewound screen still shows the dropped command"
keys "$S224" C-u
type_text "$S224" "!cat file.txt"
wait_for 5 "$S224" -F "cat file.txt" || fail "the box took no keys while the files were being reset"
keys "$S224" Enter
: >"$GO"
read_back="$(wait_pane 10 "$S224" -E '⎿ +(pristine|mutated)')"
dump "!cat file.txt, sent before the reset was over" "$read_back"
expect_has "$read_back" -E '⎿ +pristine' "a command sent behind a rewind ran on files not yet reset"
expect_has "$read_back" -F "Reset files to the checkpoint for that message" "nothing said that the files were reset"
# The same of a page that lists files: the one skill is newer than the message.
say "$S224"
mkdir -p "$WORK224/skills/late-skill"
printf -- '---\nname: late-skill\ndescription: Written since\n---\nLate.\n' >"$WORK224/skills/late-skill/SKILL.md"
rm -f "$GO" "$BEGUN"
rewind "$S224"
poll 5 test -e "$BEGUN" || fail "the second rewind never began to reset the files"
wait_for 5 "$S224" -E "^❯ $USER_MSG" || fail "the rewound message never came back to the composer"
keys "$S224" C-u
submit "$S224" "/skills"
wait_for 1 "$S224" -F "late-skill" && fail "/skills listed a skill the reset was about to take away"
: >"$GO"
listed="$(wait_pane 10 "$S224" -F "No skills found")"
dump "/skills, opened before the reset was over" "$listed"
expect_has "$listed" -F "No skills found" "/skills never opened on the files as they were reset"
tmux kill-session -t "$S224" 2>/dev/null

# ---- (b) a picture from the working directory ----
# Phase 107d's two pictures: 100x60, solid red and solid blue, drawn as six
# rows of coloured half-block cells that `capture-pane -e` can read.
S224B="${S}_picture"
WORK224B="$(work_dir picture)"
RED_PNG64='iVBORw0KGgoAAAANSUhEUgAAAGQAAAA8CAIAAAAfXYiZAAAAYUlEQVR42u3QQQ0AAAgAoetfWiv4dmwkoCmOFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUvWUwvLB1nqu2gyFwAAAABJRU5ErkJggg=='
BLUE_PNG64='iVBORw0KGgoAAAANSUhEUgAAAGQAAAA8CAIAAAAfXYiZAAAAYUlEQVR42u3QQQ0AAAgAoetfWiv4dmwkoBrOFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUvWSwsXNVnq7UnP2gAAAABJRU5ErkJggg=='
printf '%s' "$RED_PNG64" | base64 -d >"$WORK224B/shot.png"
printf '%s' "$BLUE_PNG64" | base64 -d >"$SMOKE_TMP/blue.png"
day="$SMOKE_TMP/picture-sessions/2026/12/30"
mkdir -p "$day"
{
	printf '{"timestamp":"2026-12-30T10:00:00.000Z","type":"session_meta","payload":{"id":"smoke-224","timestamp":"2026-12-30T10:00:00.000Z","cwd":"%s","model":"dummy_model_name","originator":"alter-zero","version":"0.26.0"}}\n' "$WORK224B"
	printf '{"timestamp":"2026-12-30T10:00:01.000Z","type":"message","payload":{"role":"user","text":"look at shot.png","timestamp":"10:00 AM"}}\n'
	printf '{"timestamp":"2026-12-30T10:00:02.000Z","type":"tool","payload":{"name":"Read","args":"%s/shot.png","ok":true,"output":"Read image (PNG, 100x60, 154 B)","timestamp":"10:00 AM","shell":false,"truncated":false,"arguments":"{\\"path\\":\\"%s/shot.png\\"}"}}\n' "$WORK224B" "$WORK224B"
} >"$day/rollout-2026-12-30T10-00-00-22333333.jsonl"
# drawn SESSION RGB — how many rows of the screen and the scrollback show a
# picture's solid colour.
drawn() { pane "$1" -e -S - | grep -c "38;2;${2}m"; }
shows() { [ "$(drawn "$1" "$2")" -ge 6 ]; }
launch -c "$WORK224B" "$S224B" 100 40 "$(ck_env picture) ALTER_ZERO_IMAGE_PROTOCOL=halfblocks ALTER_ZERO_IMAGE_CELL_SIZE=5x10 $BIN_ABS --continue"
poll 10 shows "$S224B" "255;0;0" || fail "precondition: the recorded picture was never drawn"
# A command's end is a checkpoint too, of the red one.
submit "$S224B" "!echo ready"
wait_settled 10 "$S224B" -F "⎿  ready" >/dev/null || fail "the first ! command never settled"
say "$S224B"
submit "$S224B" "!cp '$SMOKE_TMP/blue.png' shot.png; echo copied"
wait_settled 10 "$S224B" -F "copied" >/dev/null || fail "the ! command never settled"
cmp -s "$SMOKE_TMP/blue.png" "$WORK224B/shot.png" || fail "the ! command did not change the picture"
rewind "$S224B"
wait_for 10 "$S224B" -E "^❯ $USER_MSG" || fail "the rewound message never came back to the composer"
poll 10 shows "$S224B" "255;0;0" || poll 1 shows "$S224B" "0;0;255"
red="$(drawn "$S224B" "255;0;0")"
blue="$(drawn "$S224B" "0;0;255")"
dump "rewound to before the picture changed: $red rows of it red, $blue blue" "$(pane "$S224B")"
cmp -s "$SMOKE_TMP/blue.png" "$WORK224B/shot.png" && fail "the picture's file was not put back"
expect_eq "$blue" 0 "the picture was drawn before its file was put back"
expect_eq "$red" 6 "the picture is not on the rewound screen"
tmux kill-session -t "$S224B" 2>/dev/null
