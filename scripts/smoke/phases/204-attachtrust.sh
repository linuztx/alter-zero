#!/usr/bin/env bash
# Phase 204 — only the original keyboard can change hook trust or account-wide plugins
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
	frame="$(wait_pane 8 "$1" -E "$2")" || { dump "$1" "$frame"; fail "missing $2"; exit 1; }
	dump "$1 — $2" "$frame"
}
# The page was visible before the refusal. Widen the writer each time: only
# an actual repaint can extend its rule, and no key dismisses the notice.
expect_local_notice() {
	local width="$1" notice="$2" page="$3" reader
	see "$visitor" "$notice"
	tmux resize-window -t "$host" -x "$width" -y 38
	see "$host" "^(─){$width}$"
	expect_has "$frame" -F "$page" "writer lost $page after refusal"
	expect_lacks "$frame" -F 'original terminal' "visitor notice reached the writer: $notice"
	reader="$(pane "$visitor")"
	dump "visitor after writer redraw — $notice" "$reader"
	expect_has "$reader" -F "$notice" 'visitor notice expired before writer redraw'
}
launch -n -c "$work" "$host" 110 38 "env $CFG_ENV_NOHIST ALTER_ZERO_HOOKS=1 $BIN_ABS"
see "$host" 'Esc to continue without trusting'
keys "$host" Escape
see "$host" '^❯'
submit "$host" '!echo orchard'
see "$host" '⎿  orchard'
launch -n -c "$work" "$visitor" 110 38 "env $CFG_ENV_NOHIST ALTER_ZERO_HOOKS=0 $BIN_ABS"
see "$visitor" '^❯'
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
expect_local_notice 120 'Change hook trust in the original terminal' 'Enter to trust'
keys "$host" Enter
see "$visitor" 'Enter to stop trusting'
keys "$visitor" C-c
see "$host" "$FOOTER_RE"

# A joined keyboard can browse and type a local source but cannot add it.
mkdir -p "$work/fruit/.claude-plugin"
printf '%s\n' '{"name":"fruit","plugins":[]}' >"$work/fruit/.claude-plugin/marketplace.json"
submit "$host" /plugins
see "$visitor" '→ pear +✔ enabled'
keys "$visitor" Right
see "$visitor" 'Add a marketplace…'
type_text "$visitor" './fruit'
see "$visitor" '→ \./fruit'
keys "$visitor" Enter
expect_local_notice 130 'Make account-wide changes in the original terminal' '→ ./fruit'
expect_file_lacks "$SMOKE_CFG/plugins.json" -F 'fruit' 'the visitor added a marketplace'

# The original can start a removal. A joined digit must not confirm it.
keys "$host" Left
see "$host" '→ pear +✔ enabled'
keys "$host" Enter 2
see "$visitor" 'Uninstall pear\?'
keys "$visitor" 1
expect_local_notice 140 'Confirm removal in the original terminal' 'Uninstall pear?'
[ -f "$data/keep" ] || fail 'joined confirmation deleted plugin data'
keys "$host" Enter
poll 5 test ! -e "$data/keep" || fail 'original confirmation could not remove the plugin'
