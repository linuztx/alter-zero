#!/usr/bin/env bash
# Phase 77 — the `/skills` MENU

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Browse a real directory, filter by a word found only in a description,
# recover from an empty result, and toggle a skill. Reopening the page in a
# fresh process checks the persisted setting as well as the first frame.
S77="${S}_skillsmenu"
SK_CFG="$(mktemp -d)"
SK_DIR="$(mktemp -d)"
mkdir -p "$SK_DIR/alpha-skill" "$SK_DIR/beta-skill"
cat >"$SK_DIR/alpha-skill/SKILL.md" <<'SKILL'
---
name: alpha-skill
description: The first demo skill, for the smoke suite only
---
Alpha body.
SKILL
cat >"$SK_DIR/beta-skill/SKILL.md" <<'SKILL'
---
name: beta-skill
description: Export invoices for accounting
---
Beta body.
SKILL
APP_SK="env ALTER_ZERO_TELEMETRY=0 ALTER_ZERO_PROJECT_CONFIG=0 ALTER_ZERO_CONFIG_DIR=$SK_CFG ALTER_ZERO_CHECKPOINTS=0 ALTER_ZERO_HISTORY_FILE=/dev/null ALTER_ZERO_SKILLS_DIR=$SK_DIR ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN"
launch "$S77" 90 32 "$APP_SK"
type_text "$S77" "/skil"
skills_palette="$(wait_pane 4 "$S77" -F "Browse skills and enable or disable each one")"
dump "the palette filtered to /skills" "$skills_palette"
expect_has "$skills_palette" -F "Browse skills and enable or disable each one" "/skills is missing from the slash-command palette"
keys "$S77" Enter
skills_open="$(wait_pane 4 "$S77" -E '^  → alpha-skill')"
dump "the skills menu open" "$skills_open"
for expect in '❯ Search by name or description' '2 skills · 2 enabled' '(1/2)' \
    'The first demo skill' 'Space/Enter toggle' 'Esc close'; do
	expect_has "$skills_open" -F "$expect" "the skills menu is missing '$expect'"
done
expect_has "$skills_open" -E '^  Skills( |$)' "the skills menu does not open on its title"
expect_has "$skills_open" -E '^  → alpha-skill +✔ enabled.* /alpha-skill$' "the wide menu did not put the selected preview beside the list"
expect_has "$skills_open" -E '^    beta-skill +✔ enabled' "the second skill is missing its state"
type_text "$S77" "invoices"
skills_match="$(wait_pane 4 "$S77" -E '^  → beta-skill')"
dump "a skill found by its description" "$skills_match"
expect_has "$skills_match" -F '❯ invoices' "the search text did not replace its placeholder"
expect_has "$skills_match" -F 'Export invoices for accounting' "the preview did not follow the filtered selection"
expect_has "$skills_match" -F 'Esc clear search' "the footer did not explain how to clear the filter"
expect_lacks "$skills_match" -F "alpha-skill" "the filter kept an unrelated skill"
type_text "$S77" "zzz"
skills_miss="$(wait_pane 4 "$S77" -F "No matching skills")"
dump "a search with no matches" "$skills_miss"
expect_has "$skills_miss" -F 'Esc clear search' "the empty search gives no way to recover"
expect_lacks "$skills_miss" -F 'toggle' "the empty search advertised a missing toggle target"
keys "$S77" Escape
skills_reset="$(wait_pane 4 "$S77" -E '^  → alpha-skill')"
expect_has "$skills_reset" -F 'Esc close' "Esc did not restore the unfiltered list"
# Enter flips only the highlighted row and confirms it above the frame.
keys "$S77" Enter
skills_off="$(wait_pane 4 "$S77" -E '→ alpha-skill +◯ disabled')"
dump "after Enter disabled the highlighted skill" "$skills_off"
expect_has "$skills_off" -E '→ alpha-skill +◯ disabled' "Enter did not disable alpha-skill"
expect_has "$skills_off" -F "Skill alpha-skill: disabled" "the toggle was not confirmed with a toast above the box"
expect_has "$skills_off" -E 'beta-skill +✔ enabled' "the toggle moved a sibling row's value too"
expect_has "$skills_off" -F "2 skills · 1 enabled" "the header's count did not follow the toggle"
keys "$S77" Escape
wait_for 4 "$S77" -F "dummy_model_name" || fail "Esc did not close the menu back to the composer"
tmux kill-session -t "$S77"
expect_file_has "$SK_CFG/skills.json" -F '"alpha-skill"' "the disabled skill was not persisted to skills.json"
launch "$S77" 90 32 "$APP_SK"
submit "$S77" "/skills"
skills_reopened="$(wait_pane 4 "$S77" -E '^  → alpha-skill')"
dump "a fresh process shows the persisted state" "$skills_reopened"
expect_has "$skills_reopened" -E 'alpha-skill +◯ disabled' "the disabled skill did not survive a restart"
expect_has "$skills_reopened" -E 'beta-skill +✔ enabled' "the restart lost the enabled skill's state"
expect_has "$skills_reopened" -F "2 skills · 1 enabled" "the restart's header miscounted the skills that are on"
