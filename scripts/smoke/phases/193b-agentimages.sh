#!/usr/bin/env bash
# Phase 193b — live sessions keep their own pictures across a switch and Ctrl+O
#
# The two processes both intern shot.png first. Their files, working
# directories and cell sizes differ, so forwarding a carrier id or resolving
# the path at the visitor would draw the wrong picture. Capture the real
# half-block colours just as Phase 107d does (docs/rendering/images.md,
# docs/sessions/agent-center.md).

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
export ALTER_ZERO_AGENT_CENTER=1
export ALTER_ZERO_IMAGE_PROTOCOL=halfblocks

owner="${S}_owner"
visitor="${S}_visitor"
owner_dir="$(work_dir owner)"
visitor_dir="$(work_dir visitor)"
day="$SMOKE_SESSIONS/2026/07/23"
mkdir -p "$day"

# Phase 107d's red and blue 100×60 PNGs, each under the same relative path.
printf '%s' 'iVBORw0KGgoAAAANSUhEUgAAAGQAAAA8CAIAAAAfXYiZAAAAYUlEQVR42u3QQQ0AAAgAoetfWiv4dmwkoCmOFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUvWUwvLB1nqu2gyFwAAAABJRU5ErkJggg==' | base64 -d >"$owner_dir/shot.png"
printf '%s' 'iVBORw0KGgoAAAANSUhEUgAAAGQAAAA8CAIAAAAfXYiZAAAAYUlEQVR42u3QQQ0AAAgAoetfWiv4dmwkoBrOFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUuWLBTIkiVLliwUyJIlS5YsFMiSJUvWSwsXNVnq7UnP2gAAAABJRU5ErkJggg==' | base64 -d >"$visitor_dir/shot.png"

seed_picture() {
	local dir="$1" id="$2" colour="$3"
	cat >"$day/rollout-2026-07-23T10-00-00-$id.jsonl" <<JSON
{"timestamp":"2026-07-23T10:00:00.000Z","type":"session_meta","payload":{"id":"$id","timestamp":"2026-07-23T10:00:00.000Z","cwd":"$dir","model":"dummy_model_name","originator":"alter-zero","version":"0.1.0"}}
{"timestamp":"2026-07-23T10:00:01.000Z","type":"message","payload":{"role":"user","text":"Inspect the $colour card","timestamp":"10:00 AM"}}
{"timestamp":"2026-07-23T10:00:02.000Z","type":"tool","payload":{"name":"Read","args":"shot.png","ok":true,"output":"Read image (PNG, 100x60, 154 B)","timestamp":"10:00 AM","shell":false,"truncated":false}}
{"timestamp":"2026-07-23T10:00:03.000Z","type":"message","payload":{"role":"assistant","text":"The $colour card.","timestamp":"10:00 AM"}}
JSON
}
seed_picture "$owner_dir" 193b0001 red
seed_picture "$visitor_dir" 193b0002 blue

# The solid images put one run of their foreground colour on each row.
# Check the page and both colours on the very same capture.
picture_ready() {
	local raw
	raw="$(pane "$1" -e)"
	picture="$(sed -E $'s/\x1b\\[[0-9;?]*[A-Za-z]//g' <<<"$raw")"
	red_rows="$(grep -cF '38;2;255;0;0m' <<<"$raw")"
	blue_rows="$(grep -cF '38;2;0;0;255m' <<<"$raw")"
	has "$picture" -F "$2" && [ "$red_rows" -eq "$3" ] && [ "$blue_rows" -eq "$4" ]
}

check_picture() { # label, terminal, page marker, expected red and blue rows
	local label="$1" picture red_rows blue_rows
	shift
	if ! poll 5 picture_ready "$@"; then
		fail "$label expected '$2' with $3 red and $4 blue picture rows"
	fi
	dump "$label — $red_rows red and $blue_rows blue rows" "$picture"
}

# The owner reserves six rows at 5×10 and the visitor eight at 4×8.
# Attaching must preserve the owner's six rows on both screens.
launch -c "$owner_dir" "$owner" 96 34 "env ALTER_ZERO_IMAGE_CELL_SIZE=5x10 $APP_ABS --resume 193b0001"
launch -c "$visitor_dir" "$visitor" 104 38 "env ALTER_ZERO_IMAGE_CELL_SIZE=4x8 $APP_ABS --resume 193b0002"
check_picture "owner before attachment" "$owner" "The red card." 6 0
check_picture "visitor before attachment" "$visitor" "The blue card." 0 8

keys "$visitor" Left
center="$(wait_pane 5 "$visitor" -F 'All 2')" || {
	dump "live sessions" "$center"
	fail "the agent command center did not list both running sessions"
	exit 1
}
dump "live sessions" "$center"
# The same relative path is clickable. Read the raw terminal output as
# in Phase 113 so this also works on tmux versions that omit hyperlinks
# from a pane capture (docs/rendering/links.md).
stream="$SMOKE_TMP/visitor.raw"
tmux pipe-pane -t "$visitor" -o "cat >> '$stream'"
keys "$visitor" Down Enter
check_picture "visitor attached to the owner" "$visitor" "The red card." 6 0
wait_file 4 "$stream" -aE $']8;id=az[0-9]+;file:///[^\x1b]*/owner/shot\\.png\x1b' ||
	fail "the shared Read link did not target the owner's shot.png"

# Open the shared transcript from the visitor's keyboard. Switching home
# must leave the owner's transcript open and restore the visitor's picture.
keys "$visitor" C-o
check_picture "owner transcript" "$owner" "T R A N S C R I P T" 6 0
check_picture "mirrored transcript" "$visitor" "T R A N S C R I P T" 6 0
keys "$visitor" C-g
wait_for 5 "$visitor" -F 'Agent command center' || fail "Ctrl+G did not leave the mirrored transcript for the picker"
keys "$visitor" h
check_picture "visitor back home" "$visitor" "The blue card." 0 8
check_picture "owner still in the transcript" "$owner" "T R A N S C R I P T" 6 0

# A third terminal speaks kitty, even though the owner uses half blocks.
# The live frame must become an actual image in this terminal. As in
# phase 107b, read the transmit command from the wire, then check that
# later frames showing that image did not upload it again.
kitty="${S}_kitty"
launch -c "$(work_dir kitty)" "$kitty" 112 40 "env ALTER_ZERO_IMAGE_PROTOCOL=kitty ALTER_ZERO_IMAGE_CELL_SIZE=5x10 $APP_ABS"
require_pane_text "$kitty" '← for agents'
kitty_raw="$SMOKE_TMP/kitty.raw"
tmux pipe-pane -t "$kitty" -o "cat >> '$kitty_raw'"
keys "$kitty" C-g
require_pane_text "$kitty" 'All 3'
type_text "$kitty" '/red card'
require_pane_text "$kitty" 'All 1'
keys "$kitty" Enter
require_pane_text "$kitty" 'T R A N S C R I P T'
transmit=$'\x1b_G[^;]*a=T'
wait_file 5 "$kitty_raw" -aE "$transmit" ||
	fail 'the kitty visitor never received the transcript picture'
keys "$kitty" C-o
require_pane_text "$owner" '← for agents'
type_text "$owner" 'show the picture here'
require_pane_text "$kitty" 'show the picture here'
keys "$kitty" C-g h
require_pane_text "$kitty" '~/kitty'
wait_file 5 "$kitty_raw" -aF $'\x1b[?1049l' || fail 'the kitty viewer did not return to the primary screen'
uploads="$(grep -aoE "$transmit" "$kitty_raw" | wc -l | tr -d ' ')"
expect_eq "$uploads" 1 'the kitty visitor should upload the same picture only once'
