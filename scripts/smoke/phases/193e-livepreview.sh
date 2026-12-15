#!/usr/bin/env bash
# Phase 193e — a live /resume preview fits both terminals and resumes only once
#
# Phase 188's long line fits the owner, wraps on the viewer, and must not
# lose its tail. As in phase 185, a page jump uses the list the keyboard
# sees. Opening and resuming a different conversation keeps the
# same attachment. A later /clear replaces both histories.
# See docs/sessions/resume.md and docs/sessions/command-center.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
smoke_live_sessions
owner="${S}_owner"
viewer="${S}_viewer"
live="$LIVE_ENV ALTER_ZERO_STARTUP_DELAY_MS=150 $BIN_ABS"
project="$(cd "$(work_dir preview)" && pwd -P)"
day="$SMOKE_SESSIONS/2020/01/02"
long="this answer is one long line that wraps on an eighty-column screen and fits whole on a wide one"
mkdir -p "$day"
python3 - "$day/rollout-2020-01-02T09-00-00-193e0001.jsonl" "$project" "$long" <<'PY'
import json
import os
from pathlib import Path
import sys

rollout, cwd, answer = sys.argv[1:]
stamp = "2020-01-02T09:00:00.000Z"
with open(rollout, "w") as out:
    def record(kind, **payload):
        print(json.dumps(dict(timestamp=stamp, type=kind, payload=payload)), file=out)
    record("session_meta", id="193e0001", timestamp=stamp, cwd=cwd,
           model="dummy_model_name", originator="alter-zero", version="0.1.0")
    record("message", role="user", text="Saved question", timestamp="9:00 AM")
    record("message", role="assistant", text=answer, timestamp="9:00 AM")
    record("message", role="user", text="More lines", timestamp="9:01 AM")
    record("message", role="assistant", text="\n".join(f"- item {i}" for i in range(1, 41)), timestamp="9:01 AM")
for n in range(2, 31):
    other = Path(rollout).with_name(f"rollout-2020-01-02T09-00-{n:02d}-193e00{n:02d}.jsonl")
    with other.open("w") as out:
        record("session_meta", id=f"193e00{n:02d}", timestamp=stamp, cwd=cwd,
               model="dummy_model_name", originator="alter-zero", version="0.1.0")
        record("message", role="user", text=f"Older question {n}", timestamp="9:00 AM")
    os.utime(other, (1600000000 - n, 1600000000 - n))
PY

launch -c "$project" "$owner" 120 60 "$live"
launch "$viewer" 80 24 "$live"
keys "$viewer" F6
require_text "$viewer" "All 2"
keys "$viewer" Down Enter
require_text "$viewer" "F6 agents"
submit "$viewer" "/resume"
require_text "$owner" "1 / 30"
require_text "$viewer" "Saved question"
# A 24-row viewer has one live heading and an 11-session page. The
# 60-row owner has space for every session and can jump to the last.
keys "$viewer" PageDown
require_text "$owner" "12 / 30"
keys "$viewer" PageUp
require_text "$viewer" "1 / 30"
keys "$owner" PageDown
require_text "$viewer" "30 / 30"
keys "$owner" Home
require_text "$viewer" "1 / 30"
keys "$viewer" C-t
require_text "$owner" "$long"
require_text "$viewer" "item 40"
keys "$viewer" Home
require_text "$viewer" "❯ Saved question"
require_text "$viewer" "fits whole on a wide one"
expect_lacks "$(pane "$viewer")" -F "$long" "the narrow preview should wrap the long reply"
require_text "$owner" "$long"
keys "$owner" End
require_text "$viewer" "item 40"
keys "$viewer" Enter
require_text "$owner" "← for agents"
require_text "$viewer" "← for agents"
require_text "$viewer" "item 40"
submit "$viewer" "!echo STILL_JOINED"
require_text "$owner" "⎿  STILL_JOINED"
require_text "$viewer" "⎿  STILL_JOINED"
submit "$owner" "/clear"
gone() { ! pane_has "$viewer" -F "STILL_JOINED"; }
poll 5 gone || fail "a cleared history stayed in the live view"
type_text "$owner" "blank slate"
require_text "$viewer" "❯ blank slate"
keys "$viewer" F6
require_text "$viewer" "All 2"
keys "$viewer" h
require_text "$viewer" "← for agents"
expect_lacks "$(pane "$viewer" -S -80)" -F "Saved question" "a remote resume replaced the viewer's own chat"
