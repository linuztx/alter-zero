#!/usr/bin/env bash
# Phase 207 — a mid-stream resize restores the reply in the purge frame
#
# Phase 17 checks the settled screen. Here a fast markdown reply is already
# taller than the new preview slot, so the first frame has to restore its
# earlier lines to scrollback too. Waiting even one tick to do so makes those
# lines disappear briefly. Read the synchronized update itself as in Phase 94.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

session="${S}_stream_resize"
raw="$SMOKE_TMP/resize.raw"
first="A markdown tour, streamed slowly"
later="A bullet long enough"
launch "$session" 80 24 "env $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS ALTER_ZERO_CHUNK_DELAY_MS=5 $BIN" || exit 1
submit "$session" "stream some markdown"
before="$(wait_pane 15 "$session" -S - -- -F "$later")" || fail "the reply never reached the list"
dump "the partial reply before resizing" "$before"
expect_has "$before" -F "$first" "the reply had no heading before the resize"

tmux pipe-pane -t "$session" -o "cat > '$raw' && touch '$raw.done'"
tmux resize-window -t "$session" -x 72 -y 12
after="$(wait_pane 20 "$session" -S - -- -E "^$SUMMARY_RE")" || fail "the turn never settled"
tmux pipe-pane -t "$session"
poll 5 test -f "$raw.done" || fail "the resize recording never closed"
dump "the settled reply with scrollback" "$after"

if ! python3 - "$raw" "$first" "$later" <<'PY'; then
import re, sys
data = open(sys.argv[1], "rb").read()
frames = re.findall(rb"\x1b\[\?2026h(.*?)\x1b\[\?2026l", data, re.S)
purge = b"\x1b[3J"
rebuild = next((frame.partition(purge)[2] for frame in frames if purge in frame), None)
if rebuild is None:
    sys.exit("No synchronized resize purge")
if b"esc to interrupt" not in rebuild:
    sys.exit("The resize missed the active turn")
for marker in sys.argv[2:]:
    count = rebuild.count(marker.encode())
    if count != 1:
        sys.exit(f"Expected {marker!r} once in the purge frame, found {count}")
PY
	fail "the resize must restore both the earlier rows and the growing reply in the same frame"
fi
for marker in "$first" "$later"; do
	expect_eq "$(grep -cF "$marker" <<<"$after")" 1 "the settled reply should contain '$marker' once"
done
