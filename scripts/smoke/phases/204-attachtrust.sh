#!/usr/bin/env bash
# Phase 204 — only the original keyboard can change hook trust or confirm removal
# Use a harmless hook and a private plugin with data, without fetching a catalog.
. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
host="${S}_writer"
visitor="${S}_visitor"
work="$(work_dir)"
plugin="$SMOKE_CFG/plugins/installed/demo/pear"
data="$SMOKE_CFG/plugins/data/demo/pear"
mkdir -p "$plugin/.claude-plugin" "$data"
printf '%s\n' '{"name":"pear"}' >"$plugin/.claude-plugin/plugin.json"
printf '%s\n' '{"plugins":{"pear@demo":{}}}' >"$SMOKE_CFG/plugins.json"
touch "$data/keep"
printf '%s\n' '{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"true"}]}]}}' >"$SMOKE_CFG/hooks.json"

see() {
	local frame
	frame="$(wait_pane 8 "$1" -E "$2")" || { dump "$1" "$frame"; fail "missing $2"; exit 1; }
}
launch -n -c "$work" "$host" 110 38 "env $CFG_ENV_NOHIST ALTER_ZERO_HOOKS=1 $BIN_ABS"
see "$host" 'Esc to continue without trusting'
keys "$host" Escape
see "$host" '^❯'
submit "$host" '!echo orchard'
see "$host" '⎿  orchard'
launch -c "$work" "$visitor" 110 38 "env $CFG_ENV_NOHIST ALTER_ZERO_HOOKS=0 $BIN_ABS"
keys "$visitor" Left
see "$visitor" 'echo orchard +Ready'
keys "$visitor" Down Enter
see "$visitor" '⎿  orchard'

# The visitor can drill down to Stop and see the command, but not reverse
# the startup decision. The original can still act on that same detail page.
submit "$visitor" /hooks
see "$visitor" '1 hook configured'
keys "$visitor" 9
see "$visitor" '\[command\] true'
keys "$visitor" 1
see "$visitor" 'Enter to trust'
keys "$visitor" Enter
see "$visitor" 'Change hook trust in the original terminal'
see "$host" 'Enter to trust'
expect_lacks "$(pane "$host")" -F 'original terminal' 'the viewer notice reached the writer'
keys "$host" Enter
see "$visitor" 'Enter to stop trusting'
keys "$visitor" C-c
see "$host" "$FOOTER_RE"

# The original can start a removal. A joined digit must not confirm it.
submit "$host" /plugins
see "$host" '→ pear +✔ enabled'
keys "$host" Enter 2
see "$visitor" 'Uninstall pear\?'
keys "$visitor" 1
see "$visitor" 'Confirm removal in the original terminal'
see "$host" 'Uninstall pear\?'
[ -f "$data/keep" ] || fail 'joined confirmation deleted plugin data'
keys "$host" Enter
poll 5 test ! -e "$data/keep" || fail 'original confirmation could not remove the plugin'
