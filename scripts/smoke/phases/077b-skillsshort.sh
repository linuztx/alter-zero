#!/usr/bin/env bash
# Phase 77b — the `/skills` menu on a short terminal

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Walk a short list window, toggle at a narrow width, then give the same
# selection enough room for a stacked preview and finally a side preview.
# The search and toggle target must stay visible throughout the resizes.
S77B="${S}_skillsshort"
SKS_CFG="$(mktemp -d)"
SKS_DIR="$(mktemp -d)"
for name in alpha bravo charlie delta echo foxtrot; do
	mkdir -p "$SKS_DIR/$name-skill"
	cat >"$SKS_DIR/$name-skill/SKILL.md" <<SKILL
---
name: $name-skill
description: The $name demo skill, for the smoke suite only
---
Body.
SKILL
done
APP_SKS="env ALTER_ZERO_TELEMETRY=0 ALTER_ZERO_PROJECT_CONFIG=0 ALTER_ZERO_CONFIG_DIR=$SKS_CFG ALTER_ZERO_CHECKPOINTS=0 ALTER_ZERO_HISTORY_FILE=/dev/null ALTER_ZERO_SKILLS_DIR=$SKS_DIR ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN"
launch "$S77B" 54 14 "$APP_SKS"
submit "$S77B" "/skills"
sks_open="$(wait_pane 4 "$S77B" -F '↓ 3 more below')"
dump "compact page with header" "$sks_open"
for expect in '6 skills · 6 enabled' '❯ Search by name or description' '↓ 3 more below' 'Esc close'; do
	expect_has "$sks_open" -F "$expect" "the short menu is missing '$expect'"
done
expect_has "$sks_open" -E '^  Skills( |$)' "the compact page lost its header's title"
expect_has "$sks_open" -E '→ alpha-skill +✔ enabled' "the highlighted skill is off screen"
expect_lacks "$sks_open" -F 'The alpha demo skill' "the short menu retained its description"
expect_lacks "$sks_open" -F '(1/6)' "the short menu retained its counter"
expect_eq "$(printf '%s\n' "$sks_open" | grep -cE '(✔|◯) (enabled|disabled)')" 3 "the compact page should show three skill rows"
keys "$S77B" Down Down Down
sks_middle="$(wait_pane 4 "$S77B" -E '→ delta-skill')"
dump "the window rides the selection" "$sks_middle"
expect_has "$sks_middle" -F '↑ 2 more above' "the upper overflow count is missing"
expect_has "$sks_middle" -E '→ delta-skill +✔ enabled' "the selection did not follow ↓"
expect_has "$sks_middle" -F '↓ 1 more below' "the lower overflow count is missing"

tmux resize-window -t "$S77B" -x 28 -y 10
sks_shorter="$(wait_pane 4 "$S77B" -F 'Enter toggle · Esc close')"
dump "a narrow short terminal" "$sks_shorter"
expect_lacks "$sks_shorter" -E '^  Skills( |$)' "the header did not yield on ten rows"
expect_has "$sks_shorter" -E '^  ❯ Search' "the search line did not survive the resize"
expect_has "$sks_shorter" -E '→ delta-skill +✔' "the highlighted skill or its state went off screen"
expect_has "$sks_shorter" -F 'Enter toggle · Esc close' "the narrow footer lost an action"
keys "$S77B" Enter
sks_toggled="$(wait_pane 4 "$S77B" -E '→ delta-skill +◯')"
expect_has "$sks_toggled" -E '→ delta-skill +◯' "Enter did not toggle the highlighted skill"

tmux resize-window -t "$S77B" -x 54 -y 30
sks_stacked="$(wait_pane 4 "$S77B" -E '^ +\$delta-skill$')"
dump "the preview under the list" "$sks_stacked"
expect_has "$sks_stacked" -E '^ +\$delta-skill$' "the narrow preview title did not get its own line"
expect_has "$sks_stacked" -F 'The delta demo skill' "the preview description was absent"
tmux resize-window -t "$S77B" -x 100 -y 30
sks_wide="$(wait_pane 4 "$S77B" -E 'bravo-skill .*\$delta-skill')"
dump "the preview beside the list" "$sks_wide"
expect_has "$sks_wide" -E 'bravo-skill .*\$delta-skill' "the wide preview did not move beside the list"
for expect in '(4/6)' 'The delta demo skill' '6 skills · 5 enabled' 'foxtrot-skill'; do
	expect_has "$sks_wide" -F "$expect" "the full page is missing '$expect'"
done
expect_lacks "$sks_wide" -F 'alpha-skill' "the full page lists more than its five-row window"
expect_lacks "$sks_wide" -F 'more below' "the full page still names hidden rows"
