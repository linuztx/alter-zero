#!/usr/bin/env bash
# Phase 201 — local Ctrl+D pages and pictures in a live chat across terminals
# The writer and visitor have different checkouts and cell sizes. A paste
# and a relative-path read must draw under their own cells, also in Ctrl+O.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
host="${S}_writer"
reader="${S}_reader"
work="$(work_dir writer)"
other="$(work_dir visitor)"
day="$SMOKE_SESSIONS/2026/07/23"
mkdir -p "$day"
# A 100x60 gradient with contrasting upper and lower halves in every cell.
python3 -I - "$work/shot.png" <<'PY' || exit 1
import struct, sys, zlib

def chunk(tag, data):
    return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data))

pixels = b''.join(b'\0' + bytes([0, y*4, 255-y*4])*100 for y in range(60))
with open(sys.argv[1], 'wb') as f:
    f.write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>2I5B', 100, 60, 8, 2, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(pixels)) + chunk(b'IEND', b''))
PY
file="$day/rollout-2026-07-23T10-00-00-20120120.jsonl"
{
	printf '{"timestamp":"2026-07-23T10:00:00.000Z","type":"session_meta","payload":{"id":"20120120","timestamp":"2026-07-23T10:00:00.000Z","cwd":"%s","model":"dummy_model_name","originator":"alter-zero","version":"0.1.0"}}\n' "$work"
	printf '{"timestamp":"2026-07-23T10:00:00.000Z","type":"message","payload":{"role":"user","text":"cedar picture","timestamp":"10:00 AM"}}\n'
	printf '{"timestamp":"2026-07-23T10:00:00.000Z","type":"tool","payload":{"name":"Read","args":"shot.png","ok":true,"output":"Read image (PNG, 100x60, 1 KB)","timestamp":"10:00 AM","shell":false,"truncated":false,"arguments":"{\\"file_path\\":\\"shot.png\\"}"}}\n'
	printf '{"timestamp":"2026-07-23T10:00:00.000Z","type":"message","payload":{"role":"assistant","text":"This is a gradient","timestamp":"10:00 AM"}}\n'
	printf '{"timestamp":"2026-07-23T10:00:00.000Z","type":"message","payload":{"role":"user","text":"[Image #1] another picture","timestamp":"10:01 AM","images":["%s/shot.png"]}}\n' "$work"
	printf '{"timestamp":"2026-07-23T10:00:00.000Z","type":"message","payload":{"role":"assistant","text":"Two pictures","timestamp":"10:01 AM"}}\n'
} >"$file"
cmd="env $CFG_ENV_NOHIST ALTER_ZERO_IMAGE_PROTOCOL=halfblocks"
launch -c "$work" "$host" 100 40 "$cmd ALTER_ZERO_IMAGE_CELL_SIZE=10x20 $BIN_ABS --resume 20120120" || exit 1
count_pictures() { printf '%s\n' "$1" | grep -Ec '^(▀|▄)' || :; }
original="$(wait_pane 5 "$host" -S -100 -- -F 'Two pictures')" || { dump 'writer' "$original"; fail 'no fixture'; exit 1; }
expect_eq "$(count_pictures "$original")" 6 'writer must draw two three-row pictures'
launch -c "$other" "$reader" 100 40 "$cmd ALTER_ZERO_IMAGE_CELL_SIZE=5x10 $BIN_ABS" || exit 1
keys "$reader" Left
wait_for 5 "$reader" -E 'cedar picture +Ready' || { dump 'inventory' "$(pane "$reader")"; fail 'no live chat'; exit 1; }
keys "$reader" Down Enter
joined="$(wait_pane 5 "$reader" -S -100 -- -F 'Two pictures')" || { dump 'visitor' "$joined"; fail 'no chat'; exit 1; }
dump 'joined inline' "$joined"
expect_eq "$(count_pictures "$joined")" 12 'joined chat lost the pictures or used the writer cell size'
keys "$reader" C-o
transcript="$(wait_pane 5 "$reader" -F 'T R A N S C R I P T')" || { fail 'no shared transcript'; exit 1; }
expect_eq "$(count_pictures "$transcript")" 12 'Ctrl+O lost pictures'
keys "$reader" q
wait_for 5 "$reader" -E "$FOOTER_RE" || { fail 'no chat after Ctrl+O'; exit 1; }

# Both terminals read the very same context, but can compare different pages.
# A capture can see the title before tmux receives the bottom of the frame.
context_hint='tab for classifier context'
keys "$reader" C-d
context="$(wait_pane 5 "$reader" -F "$context_hint")" || { dump 'joined Ctrl+D' "$context"; fail 'Ctrl+D did not open'; exit 1; }
expect_has "$context" -F 'C O N T E X T' 'missing context title'
expect_has "$context" -F 'shot.png' 'the context is not the writer’s'
expect_has "$(pane "$host")" -E "$FOOTER_RE" 'Ctrl+D displaced the writer'
keys "$host" C-d
local="$(wait_pane 5 "$host" -F "$context_hint")" || { fail 'no writer Ctrl+D'; exit 1; }
expect_eq "$context" "$local" 'same-size context pages differ'
keys "$reader" Tab
wait_for 5 "$reader" -F 'C L A S S I F I E R' || fail 'joined Tab did not switch to the classifier'
expect_eq "$(pane "$host")" "$local" 'the visitor changed the local context page'
keys "$host" q
wait_for 5 "$host" -E "$FOOTER_RE" || fail 'writer could not close Ctrl+D'
tmux set-buffer -- 'not-a-draft'
tmux paste-buffer -p -t "$reader"
keys "$reader" Tab
wait_for 5 "$reader" -F 'C O N T E X T' || fail 'Ctrl+D failed to return from classifier'
expect_lacks "$(pane "$host")" -F 'not-a-draft' 'paste in Ctrl+D leaked to the composer'
type_text "$host" /clear
wait_for 5 "$host" -F 'Clear the conversation' || { fail 'missing command behind context'; exit 1; }
keys "$reader" q Enter
wait_for 5 "$reader" -F 'Clear the conversation' || fail 'closing Ctrl+D confirmed an unseen command'
keys "$reader" C-c
wait_for 5 "$reader" -xF '❯' || fail 'could not clear the draft'
expect_eq "$(count_pictures "$(pane "$reader" -S -100)")" 12 'returning from context lost the pictures'

submit "$reader" /context
wait_for 5 "$reader" -F 'Context usage' || { fail 'no /context'; exit 1; }
keys "$reader" C-d
wait_for 5 "$reader" -F 'C O N T E X T' || fail 'Ctrl+D from /context failed'
keys "$reader" Escape
wait_for 5 "$reader" -F 'Context usage' || fail 'Esc lost the shared page'
keys "$reader" Escape
wait_for 5 "$reader" -E "$FOOTER_RE" || fail 'Esc did not return to chat'
submit "$host" /settings
wait_for 5 "$reader" -F 'Hide thinking' || { fail 'no shared settings'; exit 1; }
type_text "$reader" images
wait_for 5 "$reader" -E '→ Show images +true' || { fail 'no Show images'; exit 1; }
keys "$reader" Enter
wait_for 5 "$host" -E '→ Show images +false' || fail 'did not disable pictures'
wait_for 5 "$reader" -E '→ Show images +false' || fail 'visitor did not see settings change'
expect_eq "$(count_pictures "$(pane "$reader" -S -100)")" 0 'Show images off left attached pictures behind'
keys "$reader" Enter
wait_for 5 "$reader" -E '→ Show images +true' || fail 'did not restore pictures'
expect_eq "$(count_pictures "$(pane "$reader" -S -100)")" 12 'Show images on did not restore attached pictures'
