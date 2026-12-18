#!/usr/bin/env bash
# Phase 132b — herdr-core terminal state (OSC 7501) and Herdr Desktop's live thread title (OSC 0)

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# herdr-core support (docs/cli/herdr.md *herdr-core: the state as an
# escape*). Run in a herdr-core terminal — HC_TERMINAL_ID set, none of
# herdr's variables — the app writes its state to the terminal itself as
# OSC 7501, `app=alter-zero` on every report: `idle` at launch, `working`
# for a turn, `blocked` with `kind=permission` and the prompt's message in
# base64 while a permission prompt waits, `done` when a turn ends on its
# own, `idle` when Esc or `/clear` cancelled it, and `state=clear` as a
# quit's last word, every one between frames. `tmux pipe-pane` records the
# bytes the app writes before tmux interprets them, attached before the app
# starts so the launch's escape is in the record too. A `!` command keeps
# the terminal's id, which `hc` needs. The thread title arrives while the
# turn is working, returns on --continue, and goes on /clear or quit.
# Classic panes get the title too but report status on the socket.
# ALTER_ZERO_HERDR=0 suppresses both in either host. The fixture unsets
# HC_TERMINAL_ID, so only these launches report.
S132B="${S}_herdrcore"
HC_GO="$SMOKE_TMP/herdr-core.go"
HC_APP="$SMOKE_TMP/herdr-app"
HC_TERMINAL="HC_TERMINAL_ID=t1 HC_TERMINAL_SOCKET=$SMOKE_TMP/hc.sock HERDR_APP_HOME=$HC_APP"

# hc_launch [--continue] SESSION RAW ENV… — run the app under ENV once
# pipe-pane records the pane's bytes into RAW, and wait for its composer.
hc_launch() {
	local resume=""
	if [ "$1" = --continue ]; then
		resume="$1"
		shift
	fi
	local sess="$1" raw="$2"
	shift 2
	rm -f "$HC_GO"
	: >"$raw"
	# Track the thread alone so losing it clears the terminal title.
	launch -n "$sess" 100 30 "until [ -e $HC_GO ]; do sleep 0.05; done; exec env $CFG_ENV_NOHIST ALTER_ZERO_TERMINAL_TITLE=thread $* $BIN $resume"
	tmux pipe-pane -t "$sess" -o "cat >> $raw"
	touch "$HC_GO"
	wait_for 10 "$sess" -E '^❯' || fail "the app never came up in $sess"
}
# hc_escapes RAW — OSC 7501 reports with `msg` decoded and OSC 0 titles in
# wire order. Prefix an empty title so command substitution keeps a clear.
hc_escapes() {
	python3 - "$1" <<'PY'
import base64, re, sys
raw = open(sys.argv[1], "rb").read()
for osc, payload in re.findall(rb"\x1b\](7501|0);([^\x07\x1b]*)(?:\x1b\\|\x07)", raw):
    if osc == b"0":
        print("title=" + payload.decode())
        continue
    keys = []
    for pair in payload.decode().split(":"):
        key, _, value = pair.partition("=")
        if key == "msg":
            value = base64.b64decode(value + "=" * (-len(value) % 4)).decode()
        keys.append(f"{key}={value}")
    print(" ".join(keys))
PY
}
hc_titles() { hc_escapes "$1" | grep '^title='; }
# hc_states RAW — the states written, in order, on one line.
hc_states() {
	hc_escapes "$1" | awk '/^state=/ { sub(/^state=/, "", $1); printf "%s%s", sep, $1; sep = " " } END { print "" }'
}
# Predicates `poll` re-runs, so each re-reads the record.
hc_last_is() { [ "$(hc_states "$1" | awk '{ print $NF }')" = "$2" ]; }
hc_has() { hc_states "$1" | grep -qw "$2"; }
# hc_frames RAW — how many synchronized frames RAW holds, and how many of
# them hold an escape: the loop writes escapes between frames, never inside
# one.
hc_frames() {
	python3 - "$1" <<'PY'
import re, sys
frames = re.findall(rb"\x1b\[\?2026h(.*?)\x1b\[\?2026l", open(sys.argv[1], "rb").read(), re.S)
print(len(frames), sum(b"\x1b]7501;" in frame or b"\x1b]0;" in frame for frame in frames))
PY
}

# (a) The launch: one `idle`, naming the app, which herdr-core shows as the
# terminal's agent and its template's `ready` waits for.
HC_RAW="$SMOKE_TMP/herdr-core.raw"
mkdir -p "$HC_APP"
printf '%s\n' '{"programs":{"lazygit":{"name":"Git"}}}' >"$HC_APP/programs.json"
hc_launch "$S132B" "$HC_RAW" "$HC_TERMINAL" ALTER_ZERO_THREAD_TITLE=1
poll 10 hc_last_is "$HC_RAW" idle || fail "the launch wrote no idle escape"
note "the launch's escapes"
hc_escapes "$HC_RAW"
expect_eq "$(hc_escapes "$HC_RAW")" "state=idle app=alter-zero" "the launch's one escape"

# Herdr Desktop watches the program table. Wait for its update, then check
# that the entry matches the reported app and the bundled icon is in place.
wait_file 5 "$HC_APP/programs.json" -F '"alter-zero"' || fail "the launch did not register Alter Zero"
dump "Herdr Desktop's program table" "$(cat "$HC_APP/programs.json")"
python3 - "$HC_APP/programs.json" <<'PY' || fail "the program table lost an entry or has a wrong profile"
import json, sys
programs = json.load(open(sys.argv[1]))["programs"]
assert programs["lazygit"] == {"name": "Git"}
profile = programs["alter-zero"]
assert profile["name"] == "Alter Zero" and profile["run"] == ["alter-zero"]
assert profile["icon"] == "my-icons/alter-zero.svg" and profile["tint"] is False
assert "az" not in profile.get("match", [])
PY
cmp -s "$HC_APP/my-icons/alter-zero.svg" "$SMOKE_ROOT/assets/crest.svg" || fail "the desktop icon is not Crest"

# (b) A turn whose write waits on a permission prompt: `working`, `blocked`
# on a permission naming the file, `working` again once answered, and
# `done` when it ends on its own.
submit "$S132B" "permission demo please"
poll 15 hc_has "$HC_RAW" blocked || fail "the permission prompt never wrote blocked"
expect_eq "$(hc_escapes "$HC_RAW" | sed -n '3p')" "title=Permission demo" "the thread title arrives between working and blocked"
wait_for 10 "$S132B" -F "Do you want to create hello.py?" || fail "no permission prompt on screen"
tmux send-keys -t "$S132B" 1
poll 15 hc_last_is "$HC_RAW" done || fail "the turn's end never wrote done"
hc_summary="$(wait_summaries 10 "$S132B" 1)"
note "the settled turn + every escape so far"
printf '%s\n' "$hc_summary"
hc_escapes "$HC_RAW"
expect_eq "$(hc_states "$HC_RAW")" "idle working blocked working done" "the states one turn with a permission prompt writes"
expect_eq "$(hc_escapes "$HC_RAW" | awk '$1 == "state=blocked"')" \
	"state=blocked kind=permission app=alter-zero msg=Create file: hello.py" \
	"the blocked escape names its need and its message"

# (c) Esc interrupts a streaming turn: its end is `idle`, the protocol's
# word for a cancel, not `done`.
submit "$S132B" "hello there"
wait_for 4 "$S132B" -F "Happy" || fail "the reply never streamed"
tmux send-keys -t "$S132B" Escape
wait_for 5 "$S132B" -F "Conversation interrupted" || fail "Esc did not interrupt the turn"
poll 5 hc_last_is "$HC_RAW" idle || fail "the interrupted turn's end did not write idle"

# A `!` command keeps the terminal's id, so `hc` works from the model's
# shells: nothing it starts writes into this terminal.
submit "$S132B" '!printf "hc=%s\n" "${HC_TERMINAL_ID-unset}"'
hc_env="$(wait_pane 10 "$S132B" -F "hc=t1")" || fail "a ! command lost the herdr-core terminal id"
note "a ! command's view of HC_TERMINAL_ID"
printf '%s\n' "$hc_env" | grep -F "hc=" | tail -1
poll 10 hc_last_is "$HC_RAW" done || fail "the ! command's end never wrote done"

# /clear in the middle of a turn cancels it too: `idle`, not `done`.
submit "$S132B" "hello there"
poll 5 hc_last_is "$HC_RAW" working || fail "the turn before /clear never wrote working"
submit "$S132B" "/clear"
poll 5 hc_last_is "$HC_RAW" idle || fail "/clear in the middle of a turn did not write idle"
expect_eq "$(hc_titles "$HC_RAW")" $'title=Permission demo\ntitle=' "one title across status changes, then /clear removes it"

# (d) The quit clears the terminal's record, last.
submit "$S132B" "/quit"
wait_gone 5 "$S132B" || fail "the app did not exit on /quit"
poll 5 hc_last_is "$HC_RAW" clear || fail "the quit wrote no clear"
note "every escape the session wrote"
hc_escapes "$HC_RAW"
expect_eq "$(hc_states "$HC_RAW")" "idle working blocked working done working idle working done working idle clear" \
	"the session's states, from launch to quit"
expect_eq "$(hc_escapes "$HC_RAW" | grep -c ' app=alter-zero')" "11" "every report names the app"
read -r hc_frame_count hc_framed <<<"$(hc_frames "$HC_RAW")"
[ "$hc_frame_count" -gt 0 ] || fail "the record holds no synchronized frame, so the next check proves nothing"
expect_eq "$hc_framed" "0" "frames holding an escape (of $hc_frame_count)"

# --continue restores the same title without a turn. A normal quit must
# remove it, but a launch with Thread title off leaves the shell title alone.
HC_BACK="$SMOKE_TMP/herdr-core-back.raw"
hc_launch --continue "${S132B}_back" "$HC_BACK" "$HC_TERMINAL" ALTER_ZERO_THREAD_TITLE=1
wait_for 5 "${S132B}_back" -F "─ Permission demo ─" || fail "--continue did not restore the thread title"
submit "${S132B}_back" "/quit"
wait_gone 5 "${S132B}_back" || fail "the resumed session did not quit"
poll 5 hc_last_is "$HC_BACK" clear || fail "the resumed session did not clear its status"
expect_eq "$(hc_titles "$HC_BACK")" $'title=Permission demo\ntitle=' "the resumed title and the quit's clear"
HC_HIDDEN="$SMOKE_TMP/herdr-core-hidden.raw"
# A machine running herdr-core alone has no desktop config home.
hc_launch --continue "${S132B}_hidden" "$HC_HIDDEN" "$HC_TERMINAL" "HERDR_APP_HOME=$SMOKE_TMP/no-herdr-app"
submit "${S132B}_hidden" "/quit"
wait_gone 5 "${S132B}_hidden" || fail "the session with Thread title off did not quit"
poll 5 hc_last_is "$HC_HIDDEN" clear || fail "Thread title off hid the status too"
expect_eq "$(hc_titles "$HC_HIDDEN")" "" "Thread title off hides a saved title"
[ ! -e "$SMOKE_TMP/no-herdr-app" ] || fail "the launch created a missing desktop config home"

# GNU Screen can turn Unicode title text into control bytes. An inherited
# HC_TERMINAL_ID there should still permit the ASCII status reports.
HC_SCREEN="$SMOKE_TMP/herdr-core-screen.raw"
hc_launch --continue "${S132B}_screen" "$HC_SCREEN" "$HC_TERMINAL" ALTER_ZERO_THREAD_TITLE=1 STY=123.pts-0.host
wait_for 5 "${S132B}_screen" -F "─ Permission demo ─" || fail "Screen hid the composer's title"
submit "${S132B}_screen" "/settings"
wait_for 5 "${S132B}_screen" -F "Enter/Space to change" || fail "Screen hid the settings menu"
tmux send-keys -t "${S132B}_screen" -l "title"
wait_for 5 "${S132B}_screen" -E "Terminal title +off \(unavailable\)" || fail "Screen offered a terminal title"
tmux send-keys -t "${S132B}_screen" C-c
wait_for 5 "${S132B}_screen" -F "─ Permission demo ─" || fail "the settings menu did not close"
submit "${S132B}_screen" "/quit"
wait_gone 5 "${S132B}_screen" || fail "the session inside Screen did not quit"
poll 5 hc_last_is "$HC_SCREEN" clear || fail "Screen hid the status too"
expect_eq "$(hc_titles "$HC_SCREEN")" "" "no OSC title through GNU Screen"

# (e) ALTER_ZERO_HERDR=0 turns it off: a launch and a quit write no escape —
# while the record still holds the composer, so the capture was live.
HC_OFF="$SMOKE_TMP/herdr-core-off.raw"
mkdir -p "$HC_APP-off"
hc_launch --continue "${S132B}_off" "$HC_OFF" "$HC_TERMINAL" ALTER_ZERO_THREAD_TITLE=1 ALTER_ZERO_HERDR=0 \
	"HERDR_APP_HOME=$HC_APP-off"
submit "${S132B}_off" "/quit"
wait_gone 5 "${S132B}_off" || fail "the app did not exit on /quit with ALTER_ZERO_HERDR=0"
grep -qF '❯' "$HC_OFF" || fail "the capture recorded no frame, so its silence proves nothing"
expect_eq "$(hc_escapes "$HC_OFF")" "" "ALTER_ZERO_HERDR=0 writes no escape"
[ ! -e "$HC_APP-off/programs.json" ] && [ ! -e "$HC_APP-off/my-icons" ] || fail "ALTER_ZERO_HERDR=0 wrote a profile"

# (f) A classic pane keeps status on its socket even with a herdr-core id.
# Only the saved title and its clear reach the terminal, unless opted out.
hc_classic() {
	local sess="${S132B}_$1" raw="$SMOKE_TMP/herdr-$1.raw" home="$HC_APP-$1" expected="$2"
	shift 2
	mkdir -p "$home"
	hc_launch --continue "$sess" "$raw" ALTER_ZERO_THREAD_TITLE=1 HERDR_ENV=1 HERDR_PANE_ID=w1:p3 \
		"HERDR_SOCKET_PATH=$SMOKE_TMP/no-herdr.sock" "$@" "HERDR_APP_HOME=$home"
	wait_for 5 "$sess" -F "─ Permission demo ─" || fail "$sess did not restore the thread title"
	submit "$sess" "/quit"
	wait_gone 5 "$sess" || fail "$sess did not exit on /quit"
	grep -qF '❯' "$raw" || fail "$sess recorded no frame, so its silence proves nothing"
	expect_eq "$(hc_escapes "$raw")" "$expected" "$sess terminal escapes"
	[ ! -e "$home/programs.json" ] && [ ! -e "$home/my-icons" ] || fail "$sess wrote a profile"
}
hc_classic pane $'title=Permission demo\ntitle='
hc_classic mixed $'title=Permission demo\ntitle=' "$HC_TERMINAL"
hc_classic pane_off "" ALTER_ZERO_HERDR=0
# Nested agents inherit the marker and socket but lack their own pane id.
hc_classic nested "" HERDR_PANE_ID=
