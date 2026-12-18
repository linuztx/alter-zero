#!/usr/bin/env bash
# Phase 132b — herdr-core terminal state: OSC 7501 idle, working, blocked with its need and message, done, the idle of an interrupt or a /clear, the clear on quit; the Herdr app's name and icon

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
# the terminal's id, which `hc` needs. With ALTER_ZERO_HERDR=0 nothing is written, and in a herdr pane
# the socket's reports win. The fixture unsets HC_TERMINAL_ID, so only
# these launches report.
S132B="${S}_herdrcore"
HC_GO="$SMOKE_TMP/herdr-core.go"
# The Herdr app's folder, the phase's own (docs/cli/herdr.md *The agent's
# name and icon in the Herdr app*): a session there adds its entry and icon.
HC_APP="$SMOKE_TMP/herdr-app"
HC_TERMINAL="HC_TERMINAL_ID=t1 HC_TERMINAL_SOCKET=$SMOKE_TMP/hc.sock HERDR_APP_HOME=$HC_APP"

# hc_launch SESSION RAW ENV… — run the app in a 100x30 pane under ENV once
# pipe-pane records the pane's bytes into RAW, and wait for its composer.
hc_launch() {
	local sess="$1" raw="$2"
	shift 2
	rm -f "$HC_GO"
	: >"$raw"
	launch -n "$sess" 100 30 "until [ -e $HC_GO ]; do sleep 0.05; done; exec env $CFG_ENV_NOHIST $* $BIN"
	tmux pipe-pane -t "$sess" -o "cat >> $raw"
	touch "$HC_GO"
	wait_for 10 "$sess" -E '^❯' || fail "the app never came up in $sess"
}
# hc_escapes RAW — every OSC 7501 escape in RAW, one per line: its keys as
# written, `msg` decoded from base64.
hc_escapes() {
	python3 - "$1" <<'PY'
import base64, re, sys
raw = open(sys.argv[1], "rb").read()
for m in re.finditer(rb"\x1b\]7501;([^\x07\x1b]*)(?:\x1b\\|\x07)", raw):
    keys = []
    for pair in m.group(1).decode().split(":"):
        key, _, value = pair.partition("=")
        if key == "msg":
            value = base64.b64decode(value + "=" * (-len(value) % 4)).decode()
        keys.append(f"{key}={value}")
    print(" ".join(keys))
PY
}
# hc_states RAW — the states written, in order, on one line.
hc_states() {
	hc_escapes "$1" | awk '{ sub(/^state=/, "", $1); printf "%s%s", sep, $1; sep = " " } END { print "" }'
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
print(len(frames), sum(b"\x1b]7501;" in frame for frame in frames))
PY
}

# (a) The launch: one `idle`, naming the app, which herdr-core shows as the
# terminal's agent and its template's `ready` waits for.
HC_RAW="$SMOKE_TMP/herdr-core.raw"
mkdir -p "$HC_APP"
printf '%s\n' '{ "programs": { "lazygit": { "name": "Git" } } }' >"$HC_APP/programs.json"
chmod 600 "$HC_APP/programs.json"
hc_launch "$S132B" "$HC_RAW" "$HC_TERMINAL"
poll 10 hc_last_is "$HC_RAW" idle || fail "the launch wrote no idle escape"
note "the launch's escapes"
hc_escapes "$HC_RAW"
expect_eq "$(hc_escapes "$HC_RAW")" "state=idle app=alter-zero" "the launch's one escape"

# The launch gave the Herdr app alter-zero's name and icon: the Crest's SVG beside
# Herdr's icons, and its entry added to the person's programs.json, keyed on
# the `app` above, with their own entry kept.
hc_icon_in() { cmp -s "$1/icons/alter-zero.svg" "$SMOKE_ROOT/assets/crest.svg"; }
poll 5 hc_icon_in "$HC_APP" || fail "the launch did not write the Crest icon into the Herdr app's folder"
hc_entry() {
	python3 - "$1" <<'PY'
import json, sys
programs = json.load(open(sys.argv[1]))["programs"]
print(" ".join(programs), programs.get("alter-zero", {}).get("name"), programs.get("alter-zero", {}).get("icon"))
PY
}
note "the Herdr app's programs.json"
cat "$HC_APP/programs.json"
expect_eq "$(hc_entry "$HC_APP/programs.json")" "lazygit alter-zero Alter Zero icons/alter-zero.svg" \
	"programs.json holds the person's entry, then alter-zero's"
expect_eq "$(stat -c %a "$HC_APP/programs.json" 2>/dev/null || stat -f %Lp "$HC_APP/programs.json")" "600" \
	"the rewritten programs.json keeps the person's permissions"

# (b) A turn whose write waits on a permission prompt: `working`, `blocked`
# on a permission naming the file, `working` again once answered, and
# `done` when it ends on its own.
submit "$S132B" "permission demo please"
poll 15 hc_has "$HC_RAW" blocked || fail "the permission prompt never wrote blocked"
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

# (e) ALTER_ZERO_HERDR=0 turns it off: a launch and a quit write no escape —
# while the record still holds the composer, so the capture was live.
HC_OFF="$SMOKE_TMP/herdr-core-off.raw"
hc_launch "${S132B}_off" "$HC_OFF" "$HC_TERMINAL" ALTER_ZERO_HERDR=0
submit "${S132B}_off" "/quit"
wait_gone 5 "${S132B}_off" || fail "the app did not exit on /quit with ALTER_ZERO_HERDR=0"
grep -qF '❯' "$HC_OFF" || fail "the capture recorded no frame, so its silence proves nothing"
expect_eq "$(hc_escapes "$HC_OFF")" "" "ALTER_ZERO_HERDR=0 writes no escape"

# (e2) Without the Herdr app's folder — herdr-core alone — nothing is
# created: the folder is the app's to make.
HC_NOAPP="$SMOKE_TMP/herdr-core-noapp.raw"
hc_launch "${S132B}_noapp" "$HC_NOAPP" "$HC_TERMINAL" "HERDR_APP_HOME=$SMOKE_TMP/no-herdr-app"
poll 10 hc_last_is "$HC_NOAPP" idle || fail "the launch without the app's folder wrote no idle escape"
submit "${S132B}_noapp" "/quit"
wait_gone 5 "${S132B}_noapp" || fail "the app did not exit on /quit without the app's folder"
[ ! -e "$SMOKE_TMP/no-herdr-app" ] || fail "a session created the Herdr app's folder"

# (e3) A programs.json that is a symlink — a dotfiles manager's — stays
# one, its target untouched: only a regular file is replaced.
HC_LINKAPP="$SMOKE_TMP/herdr-app-linked"
HC_LINKED="$SMOKE_TMP/dotfiles-programs.json"
HC_LINKRAW="$SMOKE_TMP/herdr-core-linked.raw"
mkdir -p "$HC_LINKAPP"
printf '%s\n' '{ "programs": { "lazygit": { "name": "Git" } } }' >"$HC_LINKED"
cp "$HC_LINKED" "$SMOKE_TMP/dotfiles-programs.before"
ln -s "$HC_LINKED" "$HC_LINKAPP/programs.json"
hc_launch "${S132B}_linked" "$HC_LINKRAW" "$HC_TERMINAL" "HERDR_APP_HOME=$HC_LINKAPP"
# The icon is written first, so once it is there the entry's turn is past.
poll 5 hc_icon_in "$HC_LINKAPP" || fail "the launch with a linked programs.json wrote no icon"
submit "${S132B}_linked" "/quit"
wait_gone 5 "${S132B}_linked" || fail "the app did not exit on /quit with a linked programs.json"
[ -L "$HC_LINKAPP/programs.json" ] || fail "the symlinked programs.json was replaced by a file"
cmp -s "$HC_LINKED" "$SMOKE_TMP/dotfiles-programs.before" || fail "the symlink's target was changed"

# (f) In a herdr pane the socket's reports win, though the id is set too
# (a dead socket: the reports fail quietly, and the quit is not delayed).
HC_PANE="$SMOKE_TMP/herdr-core-pane.raw"
hc_launch "${S132B}_pane" "$HC_PANE" "$HC_TERMINAL" HERDR_ENV=1 HERDR_PANE_ID=w1:p3 \
	"HERDR_SOCKET_PATH=$SMOKE_TMP/no-herdr.sock"
submit "${S132B}_pane" "/quit"
wait_gone 5 "${S132B}_pane" || fail "the app did not exit on /quit in a herdr pane"
grep -qF '❯' "$HC_PANE" || fail "the capture recorded no frame, so its silence proves nothing"
expect_eq "$(hc_escapes "$HC_PANE")" "" "a herdr pane writes no herdr-core escape"
