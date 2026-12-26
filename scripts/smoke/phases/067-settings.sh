#!/usr/bin/env bash
# Phase 67 — the `/settings` MENU

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# the `/settings` MENU (docs/config/settings.md). The session's knobs —
# until now environment variables you had to know about before launch — on the
# page /skills and /login share: listed in groups, each with its value, and
# the highlighted one's choices beside it. Drive it end to end: open it from
# the palette, read the page, search, change a value with each of its keys,
# confirm the toast, and close back to the composer. Then a SECOND process
# against the same config home must show the changed value — the file
# persisted it.
S67="${S}_settings"
SET_CFG="$(mktemp -d)"
APP_SET="env -u ALTER_ZERO_SHOW_THINKING ALTER_ZERO_TELEMETRY=0 ALTER_ZERO_PROJECT_CONFIG=0 ALTER_ZERO_CONFIG_DIR=$SET_CFG ALTER_ZERO_CHECKPOINTS=0 ALTER_ZERO_HISTORY_FILE=/dev/null ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN"
launch "$S67" 90 30 "$APP_SET"
# The palette lists it (a bare `/set` token filters to it).
type_text "$S67" "/set"
palette="$(wait_pane 5 "$S67" -F "Open settings menu")" ||
	fail "/settings is missing from the slash-command palette"
dump "the palette filtered to /settings" "$palette"
sleep "$SMOKE_TYPE_SETTLE"
keys "$S67" Enter
opened="$(wait_pane 5 "$S67" -F "Enter/Space to change")" || fail "/settings did not open"
dump "the settings menu open" "$opened"
for expect in "Settings" "Changes apply at once and are saved for this directory" \
	"❯ Search by name or description" \
	"↑/↓ to navigate · ←/→ or Enter/Space to change · Esc to close"; do
	expect_has "$opened" -F "$expect" "the settings menu is missing '$expect'"
done
# Only what is ALWAYS in the opening window: the first group's heading and
# its first row, with the preview beside them. The counter's SHAPE, not a
# hard-coded total: this phase is about the menu chrome, and pinning the row
# count made every later feature that adds a knob fail here instead of in its
# own phase (the Hooks row did exactly that).
expect_has "$opened" -E '^  Display +Hide thinking *$' "the first group has no heading, or the highlighted setting is not named beside the list"
expect_has "$opened" -E '^  → Hide thinking +✔ on +on \(default\) +off *$' "the first row is not marked, under the search prompt, with its value and the values it offers"
expect_has "$opened" -E '^    \(1/[0-9]+\)' "the (n/total) counter never showed"
expect_lacks "$opened" -F "Error retry" "the opening window shows more than its nine rows"
# Type-to-search narrows to one row, reaching one past the window (the cap
# hides rows, it doesn't drop them), and lists it with no heading.
type_text "$S67" "retry"
found="$(wait_pane 5 "$S67" -F "(1/1)")" || fail "the search did not narrow the list to the one match"
dump "searched for 'retry'" "$found"
expect_has "$found" -E '^  → Error retry +3 +Error retry *$' "the match is not listed with its value"
expect_has "$found" -E '\(1/1\) +0 +1 +2 +3 \(default\) +5 +10 *$' "the values a setting offers are not shown"
expect_lacks "$found" -F "Hide thinking" "the search left non-matching settings listed"
expect_lacks "$found" -E '^  Agent *$' "the search's one match still stands under a heading"
# ← and → walk the values, Enter goes on to the next one, and each toasts it.
keys "$S67" Left
wait_for 5 "$S67" -E "→ Error retry +2 " || fail "← did not move Error retry from 3 back to 2"
keys "$S67" Right
wait_for 5 "$S67" -E "→ Error retry +3 " || fail "→ did not move Error retry on to 3"
keys "$S67" Enter
cycled="$(wait_pane 5 "$S67" -E "→ Error retry +5 ")" || fail "Enter did not cycle Error retry from 3 to 5"
dump "after Enter cycled the value" "$cycled"
expect_has "$cycled" -F "Error retry: 5" "the change was not confirmed with a toast above the page"
# A row that is the user's own says its change reaches every directory.
keys "$S67" Escape
wait_for 5 "$S67" -F "Search by name or description" || fail "Esc did not clear the search"
type_text "$S67" "tips"
wait_for 5 "$S67" -F "are saved for every directory" || fail "a per-user setting does not say how far its change reaches"
keys "$S67" Escape
wait_for 5 "$S67" -F "Search by name or description" || fail "Esc did not clear the search"
# One this session can't change says why, offers no change, and refuses it.
type_text "$S67" "/mcp"
refused="$(wait_pane 5 "$S67" -F "(1/1)")" || fail "typing '/mcp' did not narrow /settings to its row"
dump "a setting that can't be changed" "$refused"
expect_has "$refused" -E '^  → MCP +– unavailable +MCP *$' "the MCP row is not unavailable with no server configured"
expect_has "$refused" -F "Unavailable — no MCP server is configured" "an unavailable setting does not say why"
expect_lacks "$refused" -F "to change" "the hint offers to change a setting that can't be"
keys "$S67" Enter
wait_for 5 "$S67" -F "Can't change MCP: no MCP server is configured" || fail "changing an unavailable setting was not refused with a toast"
# Esc clears the query, a second Esc closes back to the composer.
keys "$S67" Escape
wait_for 5 "$S67" -F "Search by name or description" || fail "Esc did not clear the search"
keys "$S67" Escape
closed="$(wait_pane 5 "$S67" -E '^❯')" || fail "the composer did not come back"
dump "closed back to the composer" "$closed"
expect_lacks "$closed" -F "Enter/Space to change" "Esc did not close the settings menu"
submit "$S67" "/quit"
wait_gone 5 "$S67" || fail "the app did not exit on /quit"

# It PERSISTED: the file records only what changed, and a fresh process against
# the same config home opens the menu already showing it.
if [ ! -f "$SET_CFG/settings.json" ]; then
	fail "no settings.json was written to the config home"
elif ! grep -q '"error_retry": *5' "$SET_CFG/settings.json"; then
	dump "settings.json" "$(cat "$SET_CFG/settings.json")"
	fail "settings.json does not record the changed value"
elif grep -q 'hide_thinking\|auto_compact' "$SET_CFG/settings.json"; then
	dump "settings.json" "$(cat "$SET_CFG/settings.json")"
	fail "settings.json records values the user never changed (defaults must stay off the wire)"
fi
S67B="${S}_settings2"
launch "$S67B" 90 30 "$APP_SET"
submit "$S67B" "/settings"
wait_for 5 "$S67B" -F "Enter/Space to change" || fail "/settings did not open in the second process"
# Error retry sits past the opening window: search for it, as a user would.
type_text "$S67B" "retry"
restored="$(wait_pane 5 "$S67B" -F "(1/1)")"
dump "a fresh process shows the saved value" "$restored"
expect_has "$restored" -E "→ Error retry +5 " "the saved setting did not survive the restart"
tmux kill-session -t "$S67B" 2>/dev/null
rm -rf "$SET_CFG"
