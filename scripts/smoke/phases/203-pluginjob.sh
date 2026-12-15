#!/usr/bin/env bash
# Phase 203 — a chat switch keeps a plugin job alive after its page closes
#
# Block a real uninstall at its first registry read. Ctrl+C closes the page
# and requests cancellation, but the uninstall can still take effect. Its
# original chat must stay live to receive the result (docs/agents/agent-center.md).

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

chat="${S}_pluginjob"
registry="$SMOKE_CFG/plugins.json"
plugin="$SMOKE_CFG/plugins/installed/demo/peach"
mkdir -p "$plugin/.claude-plugin"
printf '%s\n' '{"name":"peach"}' >"$plugin/.claude-plugin/plugin.json"
printf '%s\n' '{"plugins":{"peach@demo":{}}}' >"$registry"
launch -c "$(work_dir)" "$chat" 120 36 "$APP_ABS"
submit "$chat" '!echo orchard'
wait_for 5 "$chat" -F '⎿  orchard' || { fail 'no recorded chat'; exit 1; }
submit "$chat" /plugins
wait_for 5 "$chat" -E '→ peach +✔ enabled' || { fail 'fixture plugin not loaded'; exit 1; }
keys "$chat" Enter 2
wait_for 5 "$chat" -F 'Uninstall peach?' || { fail 'no uninstall confirmation'; exit 1; }

# Opening this FIFO for writing waits for the worker. Once paired, restore
# the file for the next chat's startup and the worker's subsequent write.
mv "$registry" "$SMOKE_TMP/installed" && mkfifo "$registry" || { fail 'no registry gate'; exit 1; }
(
	touch "$SMOKE_TMP/reading"
	poll 30 test -f "$SMOKE_TMP/release" && cat "$registry"
) >"$registry" &
gate=$!
smoke_on_exit '[ -f "$SMOKE_TMP/release" ] || kill "$gate"'
keys "$chat" Enter
poll 5 test -f "$SMOKE_TMP/reading" || { fail 'worker did not reach the registry'; exit 1; }
mv -f "$SMOKE_TMP/installed" "$registry" || { fail 'could not restore registry'; exit 1; }
keys "$chat" C-c
wait_for 5 "$chat" -E "$FOOTER_RE" || { fail 'plugin page did not close'; exit 1; }
keys "$chat" Left n
wait_for 5 "$chat" -xF '❯' || { fail 'no new chat'; exit 1; }
keys "$chat" Left
parked="$(wait_pane 5 "$chat" -E 'echo orchard +(Inactive|Ready)')" || fail 'original chat not listed'
dump 'while uninstall waits' "$parked"
expect_has "$parked" -E 'echo orchard +Ready' 'the switch retired a chat with a pending plugin job'

touch "$SMOKE_TMP/release"
wait "$gate" || fail 'could not supply the registry'
wait_file 5 "$registry" -xF '{}' || fail 'the uninstall did not finish'
keys "$chat" Down Enter
result="$(wait_pane 5 "$chat" -F 'Uninstalled peach')" || fail 'the owning chat lost the plugin result'
dump 'back on the original chat' "$result"
expect_has "$result" -F '⎿  orchard' 'the completion reached a different chat'

# Once the answer lands, another switch can release the idle owner as usual.
keys "$chat" Left n
wait_for 5 "$chat" -xF '❯' || { fail 'could not leave the idle chat'; exit 1; }
keys "$chat" Left
idle="$(wait_pane 5 "$chat" -E 'echo orchard +Inactive')" || fail 'chat retained after consuming the plugin result'
dump 'after a completed uninstall' "$idle"
