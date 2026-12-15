#!/usr/bin/env bash
# Phase 193b — live pictures, overlays and local terminal protocols
#
# A 100x60 picture is three half-block rows at 10x20, six at 5x10.
# Join from a different project, then add a third terminal that speaks
# kitty. All three get the picture in the chat and in the transcript.
# See docs/sessions/command-center.md and docs/rendering/images.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
smoke_live_sessions

owner="${S}_owner"
viewer="${S}_viewer"
kitty="${S}_kitty"
live="$LIVE_ENV ALTER_ZERO_IMAGE_CELL_SIZE=5x10 ALTER_ZERO_STARTUP_DELAY_MS=150"
day="$SMOKE_SESSIONS/2026/07/23"
project="$SMOKE_TMP/gradient"
mkdir -p "$day" "$project" "$SMOKE_TMP/other"
python3 - "$project" "$day/rollout-2026-07-23T10-00-00-193b0000.jsonl" <<'PY'
import json
from pathlib import Path
import struct
import sys
import zlib

project, rollout = map(Path, sys.argv[1:])
image = project / "gradient.png"
def chunk(kind, data):
    return (struct.pack(">I", len(data)) + kind + data
            + struct.pack(">I", zlib.crc32(kind + data)))
pixels = b"".join(b"\0" + bytes((0, y * 4, 255 - y * 4)) * 100 for y in range(60))
image.write_bytes(b"\x89PNG\r\n\x1a\n"
                  + chunk(b"IHDR", struct.pack(">IIBBBBB", 100, 60, 8, 2, 0, 0, 0))
                  + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))
stamp = "2026-07-23T10:00:00.000Z"
with rollout.open("w") as out:
    def record(kind, **payload):
        print(json.dumps(dict(timestamp=stamp, type=kind, payload=payload)), file=out)
    record("session_meta", id="193b0000", timestamp=stamp, cwd=str(project),
           model="dummy_model_name", originator="alter-zero", version="0.1.0")
    record("message", role="user", text="see the gradient", timestamp="10:00 AM")
    record("tool", name="Read", args=str(image), ok=True, output="Read image (PNG, 100x60, 1 KB)",
           arguments=json.dumps({"path": str(image)}), shell=False, truncated=False, timestamp="10:00 AM")
    record("message", role="assistant", text="Blue to green.", timestamp="10:00 AM")
PY

picture() {
	[ "$(pane "$1" | awk '
		/Read image \(PNG, 100x60/ { seen=1; next }
		seen && /Blue to green/ { print rows; exit }
		seen && !/^[[:space:]]*$/ { rows++ }
	')" = "${2:-6}" ]
}
join_owner() {
	keys "$1" F6
	require_text "$1" "All $2"
	keys "$1" /
	type_text "$1" "gradient"
	require_text "$1" "see the gradient"
	keys "$1" Enter
	require_text "$1" "F6 agents"
}
raw="$SMOKE_TMP/viewer.kitty"
kitty_tx() { grep -aq "$(printf '\033')_G[^;]*a=T" "$raw"; }

launch -c "$project" "$owner" 100 36 "$live ALTER_ZERO_IMAGE_CELL_SIZE=10x20 ALTER_ZERO_IMAGE_PROTOCOL=halfblocks $BIN_ABS --continue"
poll 8 picture "$owner" 3 || { pane "$owner"; fail "the owner did not load the fixture"; exit 1; }
launch -c "$SMOKE_TMP/other" "$viewer" 80 30 "$live ALTER_ZERO_IMAGE_PROTOCOL=halfblocks $BIN_ABS"
join_owner "$viewer" 2
poll 8 picture "$viewer" || fail "live chat lost the picture from another project"
dump "the attached chat" "$(pane "$viewer")"
launch -c "$SMOKE_TMP/other" "$kitty" 90 34 "$live ALTER_ZERO_IMAGE_PROTOCOL=kitty $BIN_ABS"
tmux pipe-pane -t "$kitty" "cat >'$raw'"
join_owner "$kitty" 3
poll 8 kitty_tx || fail "the viewer did not transmit the picture in its own protocol"
keys "$kitty" C-o
for target in "$owner" "$viewer" "$kitty"; do
	require_text "$target" "T R A N S C R I P T"
done
poll 8 picture "$viewer" || fail "the live transcript lost the picture"
tmux resize-window -t "$viewer" -x 64 -y 28
keys "$owner" C-o
require_text "$viewer" "← for agents"
poll 8 picture "$viewer" || fail "resizing or leaving the transcript lost the picture"
keys "$viewer" F6
require_text "$viewer" "All 3"
keys "$viewer" h
require_text "$viewer" "← for agents"
expect_lacks "$(pane "$viewer" -S -60)" -F "Blue to green" "the picture leaked into home scrollback"
type_text "$kitty" "still connected"
require_text "$owner" "❯ still connected"
