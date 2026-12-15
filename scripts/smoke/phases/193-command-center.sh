#!/usr/bin/env bash
# Phase 193 — live agent command center, independent terminals operating the same chat
#
# A is the owner and B has a home chat of its own. A switch must leave B's
# work and draft intact and must never give B a second recorder for A's chat.
# In particular, editing is visible *before* either side sends a message.
# See docs/sessions/command-center.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
smoke_live_sessions

owner="${S}_owner"
viewer="${S}_viewer"
live="$LIVE_ENV ALTER_ZERO_STARTUP_DELAY_MS=150 $BIN_ABS"
title='Agent command center'
caret_at() { [ "$(tmux display-message -p -t "$1" '#{cursor_flag} #{cursor_x}')" = "1 $2" ]; }
not_shown() { ! pane_has "$1" -F "$2"; }

# Keep the shell as tmux's child, so tmux will not automatically resume
# the chat when this phase pauses its process to delay a reply.
launch "$owner" 100 32 "$live; :"
launch "$viewer" 112 34 "$live"
require_text "$viewer" "← for agents"
keys "$viewer" Left
require_text "$viewer" "$title"
require_text "$viewer" "All 2"
note "two live sessions before either has a rollout"
pane "$viewer"
keys "$viewer" Down Enter
require_text "$viewer" "F6 agents"

# A busy owner can miss a discovery probe. Until its actual link closes
# the session stays current, and an explicit F6 supersedes an outstanding
# Left request. The late reply must not reopen a picker over typed input.
owner_pid="$(pane "$viewer" | sed -n '1s/.*#\([0-9][0-9]*\).*/\1/p')"
if [ -z "$owner_pid" ]; then fail "missing live owner PID"; exit 1; fi
kill -STOP "$owner_pid"
trap 'kill -CONT "$owner_pid" 2>/dev/null; smoke_finish' EXIT
keys "$viewer" Left F6
require_text "$viewer" "$title"
poll 4 not_shown "$viewer" "Finding live sessions" || fail "the slow owner blocked discovery"
expect_has "$(pane "$viewer")" -F "All 2" "a late probe hid the current session"
keys "$viewer" Escape
require_text "$viewer" "F6 agents"
keys "$viewer" h i
kill -CONT "$owner_pid"
trap smoke_finish EXIT
require_text "$owner" "❯ hi"
require_text "$viewer" "❯ hi"
keys "$owner" C-c
require_text "$viewer" "← for agents"

type_text "$owner" "hello"
require_text "$viewer" "❯ hello"
keys "$viewer" Left
poll 5 caret_at "$owner" 6 || fail "owner did not get the cursor move"
poll 5 caret_at "$viewer" 6 || fail "viewer did not show the cursor move"
keys "$viewer" Right Left X F6
require_text "$viewer" "$title"
require_text "$owner" "❯ hellXo"
keys "$viewer" Escape
require_text "$viewer" "F6 agents"
keys "$owner" End
tmux set-buffer -- " and 世界"
tmux paste-buffer -p -t "$viewer"
require_text "$owner" "❯ hellXo and 世界"
require_text "$viewer" "❯ hellXo and 世界"
keys "$viewer" C-c
require_text "$owner" "← for agents"
keys "$viewer" Left
require_text "$viewer" "$title"
expect_lacks "$(pane "$owner")" -F "$title" "opening the picker took over the other terminal"
keys "$viewer" Escape
require_text "$viewer" "F6 agents"
# h immediately follows Left in one burst. The owner must never type it.
keys "$viewer" Left h
require_text "$viewer" "← for agents"
poll 5 not_shown "$viewer" "F6 agents" || fail "quick Left h did not return home"
expect_lacks "$(pane "$owner")" -F "❯ h" "picker typeahead leaked to the owner"

# Tab also executes slash commands. The next key is for the new picker.
keys "$viewer" F6
require_text "$viewer" "All 2"
keys "$viewer" Down Enter
require_text "$viewer" "F6 agents"
type_text "$viewer" "/agents"
require_text "$owner" "❯ /agents"
keys "$viewer" Tab h
poll 5 not_shown "$viewer" "F6 agents" || fail "quick /agents Tab h did not return home"
require_text "$viewer" "← for agents"
expect_lacks "$(pane "$owner")" -F "❯ h" "Tab typeahead leaked to the owner"

# Leave work at home that settles while viewing the other session.
submit "$viewer" "!while [ ! -e $SMOKE_TMP/ready ]; do sleep 0.1; done; echo HOME''_SETTLED"
require_text "$viewer" "Running…"
type_text "$viewer" "draft at home"
keys "$viewer" F6
require_text "$viewer" "All 2"
require_text "$viewer" "Working 1"
keys "$viewer" Down Enter
require_text "$viewer" "F6 agents"
touch "$SMOKE_TMP/ready"

submit "$viewer" "permission demo from viewer"
require_text "$owner" "Do you want to create hello.py?"
require_text "$viewer" "Do you want to create hello.py?"
keys "$viewer" F6
require_text "$viewer" "Needs you 1"
keys "$viewer" Escape
require_text "$viewer" "Do you want to create hello.py?"
keys "$viewer" Tab
require_text "$owner" "Enter to reject with this feedback"
type_text "$owner" "feedback from owner"
require_text "$viewer" "feedback from owner"
keys "$viewer" Escape
require_text "$viewer" "Esc to cancel · Tab to amend"
keys "$viewer" 1
require_text "$owner" "Wrote 8 lines to hello.py"
require_text "$viewer" "Wrote 8 lines to hello.py"
require_text "$viewer" "the file is written"
keys "$viewer" C-o
require_text "$owner" "T R A N S C R I P T"
require_text "$viewer" "T R A N S C R I P T"
tmux resize-window -t "$viewer" -x 64 -y 24
keys "$owner" C-o
require_text "$viewer" "← for agents"
type_text "$owner" "owner draft after resize"
require_text "$viewer" "❯ owner draft after resize"
# The owner can coalesce these two resizes into one unchanged screen.
# The viewer must still put back the rows the terminal clipped.
tmux resize-window -t "$viewer" -x 20 -y 6
poll 5 not_shown "$viewer" "owner draft after resize" || fail "the short screen never clipped the draft"
tmux resize-window -t "$viewer" -x 64 -y 24
require_text "$viewer" "❯ owner draft after resize"
require_text "$viewer" "dummy_model_name"
note "attached to the same live composer, narrower than its owner"
pane "$viewer"
keys "$viewer" F6
require_text "$viewer" "$title"
keys "$viewer" h
require_text "$viewer" "❯ draft at home"
require_text "$viewer" "HOME_SETTLED"
expect_lacks "$(pane "$viewer" -S -100)" -F "permission demo from viewer" "guest message entered home scrollback"
require_text "$owner" "owner draft after resize"
# Exactly one record of the shared send, in exactly one of the two chats.
expect_eq "$(find "$SMOKE_SESSIONS" -name 'rollout-*.jsonl' | wc -l | tr -d ' ')" 2 "extra or missing conversation"
expect_eq "$(find "$SMOKE_SESSIONS" -name 'rollout-*.jsonl' -exec grep -hF 'permission demo from viewer' {} + | wc -l | tr -d ' ')" 1 "the shared send was dropped or recorded twice"

# The explicit command still works after going home. Abruptly losing the
# owner returns the viewer home without applying keys to the wrong draft.
keys "$viewer" C-c
submit "$viewer" "/agents"
require_text "$viewer" "$title"
require_text "$viewer" "All 2"
keys "$viewer" Down Enter
require_text "$viewer" "owner draft after resize"
tmux kill-session -t "$owner"
require_text "$viewer" "Live session ended"
keys "$viewer" Escape
require_text "$viewer" "HOME_SETTLED"
poll 5 not_shown "$viewer" "F6 agents" || fail "still attached to a dead owner"
keys "$viewer" Left
require_text "$viewer" "No other live sessions"
keys "$viewer" Escape
require_text "$viewer" "← for agents"
keys "$viewer" C-c
wait_gone 5 "$viewer" || fail "home no longer quits normally"
