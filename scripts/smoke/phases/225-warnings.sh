#!/usr/bin/env bash
# Phase 225 — what isn't working is said once, counted, and fixed from /warnings
#
# A launch with a hooks.json that doesn't parse, an MCP server that can't start
# and a skill with no description says all three in one cell and counts them in
# the footer. ↓ lights the count, Enter opens the page, and Enter there goes to
# the fix. A file put right takes its warning with it, and a screen laid out
# afresh says only what is still wrong. A conversation that can't be saved is
# one too, and is saved once it can be. See docs/screen/warnings.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

session="${S}_warnings"
work="$(work_dir)"
printf '{"hooks": {,}}' >"$SMOKE_CFG/hooks.json"
printf '{"mcpServers": {"postgres": {"command": "%s"}}}' "$SMOKE_TMP/no-such-server" >"$SMOKE_CFG/mcp.json"
skills="$SMOKE_TMP/skills"
mkdir -p "$skills/release"
printf -- '---\nname: release\n---\nShip it\n' >"$skills/release/SKILL.md"

launch -c "$work" "$session" 90 34 "env $CFG_ENV_NOHIST ALTER_ZERO_SKILLS_DIR=$skills $BIN_ABS"

# The whole launch in one cell, the worst first, and the count under the box.
said="$(wait_pane 15 "$session" -F "3 things need attention · /warnings")" || fail "the launch did not say what is wrong"
dump "a launch with three things broken" "$said"
expect_has "$said" -F "⎿  ✘ hooks.json doesn't parse, so your hooks are off" "the hooks file is not named with what it costs"
expect_has "$said" -F "✘ postgres failed to start" "the server that can't start is not named"
expect_has "$said" -F "⚠ Skill release isn't loaded" "the skill is not named"
expect_has "$said" -E "$(footer_model_re 'dummy_model_name · ⚠ 3 warnings')" "the footer does not count them"

# ↓ and Enter, and the page says how to fix the highlighted one.
keys "$session" Down
keys "$session" Enter
page="$(wait_pane 5 "$session" -F "Enter to copy the path")" || fail "Enter on the count did not open the page"
dump "/warnings" "$page"
expect_has "$page" -E '^  Warnings$' "the page has no title"
expect_has "$page" -F "❯ ✘ hooks.json doesn't parse" "the worst is not highlighted"
expect_has "$page" -F "restart Alter Zero" "the page does not say how to fix it"
keys "$session" Down
wait_for 5 "$session" -F "Enter to open /mcp" || fail "the hint does not follow the highlight"
keys "$session" Enter
server="$(wait_pane 5 "$session" -F "Postgres MCP Server")" || fail "Enter did not go to the server's own page"
dump "the server's page" "$server"
keys "$session" C-c
wait_for 5 "$session" -E "$FOOTER_RE" || fail "the manager did not close"

# The skill put right is gone from the page and the count…
printf -- '---\nname: release\ndescription: Ship it\n---\nShip it\n' >"$skills/release/SKILL.md"
submit "$session" /warnings
listed="$(wait_pane 5 "$session" -E '^  Warnings$')" || fail "/warnings did not open the page"
expect_lacks "$(sed -n '/^  Warnings$/,$p' <<<"$listed")" -F "Skill release" "the page still lists a skill that loads"
keys "$session" Escape
wait_for 5 "$session" -E "$(footer_model_re 'dummy_model_name · ⚠ 2 warnings')" || fail "the count did not drop"

# …and a screen laid out afresh says only what is left.
submit "$session" /clear
fresh="$(wait_pane 5 "$session" -F "2 things need attention")" || fail "/clear lost what is still wrong"
dump "after /clear" "$fresh"
expect_lacks "$fresh" -F "Skill release" "a fixed problem is said again"
expect_lacks "$fresh" -F "3 things" "the old cell outlived the rebuild"
tmux kill-session -t "$session"

# A conversation with nowhere to go says so, once for all its failed writes, and
# /archive won't put away what isn't saved. The way cleared, it is saved whole
# with no key touched.
rm -f "$SMOKE_CFG/hooks.json" "$SMOKE_CFG/mcp.json"
unsaved="${S}_warnings_unsaved"
sessions="$SMOKE_TMP/sessions-blocked"
echo "in the way" >"$sessions"
launch -c "$work" "$unsaved" 90 34 "env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$sessions $BIN_ABS"
wait_for 15 "$unsaved" -E "$FOOTER_RE" || fail "the second launch did not come up"
submit "$unsaved" "!echo keep these words"
alone="$(wait_pane 5 "$unsaved" -F "● This conversation isn't being saved")" || fail "nothing says the conversation isn't saved"
dump "a conversation that can't be saved" "$alone"
[ "$(grep -cF "isn't being saved" <<<"$alone")" = 1 ] || fail "it is said once for every failed write"
expect_has "$alone" -E "$(footer_model_re 'dummy_model_name · ⚠ 1 warning')" "the footer does not count it"
submit "$unsaved" /archive
wait_for 5 "$unsaved" -F "Archive this conversation?" || fail "/archive did not ask"
keys "$unsaved" Down
keys "$unsaved" Enter
wait_for 5 "$unsaved" -F "Can't archive: this conversation isn't being saved" || fail "/archive does not refuse it"
rm -f "$sessions"
is_saved() { ! pane_has "$unsaved" -F "⚠ 1 warning"; }
poll 20 is_saved || fail "it was not tried again by itself"
rollout="$(find "$sessions" -name '*.jsonl')"
grep -qF "echo keep these words" "$rollout" || fail "the saved conversation lacks what was said"
tmux kill-session -t "$unsaved"
