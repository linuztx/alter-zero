#!/usr/bin/env bash
# Phase 205 — a parked writer adopts hook revocations and project plugin changes
# A private stub provider, a harmless marker hook and a local stdio server.
# The second keyboard keeps the first writer live without changing its focus.
. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin
writer="${S}_writer"
visitor="${S}_visitor"
work="$(work_dir)"
see() {
	frame="$(wait_pane 10 "$1" -E "$2")" || { dump "$1" "$frame"; fail "missing $2"; exit 1; }
	dump "$1 — $2" "$frame"
}

# Use real hook dispatch: the offline demo would skip Stop altogether.
python3 - "$SMOKE_TMP/port" <<'PY' &
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send(b'{"object":"list","data":[{"id":"stub-model"}]}', 'application/json')

    def do_POST(self):
        self.rfile.read(int(self.headers.get('content-length', 0)))
        self.send(b'data: {"choices":[{"delta":{"content":"Done."}}]}\n\n'
                  b'data: {"choices":[{"delta":{},"finish_reason":"stop"}]}\n\n'
                  b'data: [DONE]\n\n', 'text/event-stream')

    def send(self, data, kind):
        self.send_response(200)
        self.send_header('content-type', kind)
        self.send_header('content-length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_args):
        pass

server = HTTPServer(('127.0.0.1', 0), Fixture)
Path(sys.argv[1]).write_text(str(server.server_port))
server.serve_forever()
PY
smoke_on_exit kill "$!"
poll 5 test -s "$SMOKE_TMP/port" || { fail 'no stub'; exit 1; }
printf '[providers.stub]\nname = "Stub"\n[providers.stub.kwargs]\napi_base = "http://127.0.0.1:%s/v1"\n' "$(<"$SMOKE_TMP/port")" >"$SMOKE_TMP/stub.toml"
printf '%s\n' '{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"touch ran"}]}]}}' >"$SMOKE_CFG/hooks.json"

# Phase 161's stdio probe: discover and tools/list. No remote servers.
plugin="$SMOKE_TMP/local/guard"
mkdir -p "$plugin/.claude-plugin" "$SMOKE_TMP/visitor"
printf '%s\n' '{"name":"guard"}' >"$plugin/.claude-plugin/plugin.json"
spare="$SMOKE_CFG/plugins/installed/demo/spare"
mkdir -p "$spare/.claude-plugin"
printf '%s\n' '{"name":"spare"}' >"$spare/.claude-plugin/plugin.json"
# This plugin is edited in place between reloads, not a managed update.
printf '{"plugins":{"guard@demo":{"root":"%s"},"spare@demo":{}}}\n' "$plugin" >"$SMOKE_CFG/plugins.json"
printf '%s\n' '{"mcpServers":{"probe":{"command":"sh","args":["${CLAUDE_PLUGIN_ROOT}/server.sh"]}}}' >"$plugin/.mcp.json"
printf '%s\n' '{"mcpServers":{"orchard":{"command":"sh","args":["./orchard.sh"]},"legacy":{"command":"sh","args":["./orchard.sh"]}}}' >"$work/.mcp.json"
# A review approval must not clear this old per-directory disable; only
# an explicit /mcp Enable does that, once, for both live managers.
printf '{"projects":{"%s":{"disabled":["legacy"]}}}\n' "$work" >"$SMOKE_CFG/mcp.json"
cat >"$plugin/server.sh" <<'SH'
if [ "$1" = replacement ]; then touch "${CLAUDE_PLUGIN_ROOT}/started"; fi
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","supportedVersions":["2026-07-28"],"capabilities":{"tools":{}},"ttlMs":60000,"cacheScope":"public","_meta":{"io.modelcontextprotocol/serverInfo":{"name":"probe","version":"1.0"}}}}'
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"resultType":"complete","tools":[{"name":"echo_text","description":"Echo text","inputSchema":{"type":"object"}}],"ttlMs":60000,"cacheScope":"public"}}'
cat >/dev/null
SH
cp "$plugin/server.sh" "$work/orchard.sh"
app="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PROJECT_CONFIG=1 ALTER_ZERO_HOOKS=1 ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/stub.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in $BIN_ABS"
launch -n -c "$work" "$writer" 135 43 "$app"
see "$writer" 'Esc to continue without trusting'
keys "$writer" Enter
see "$writer" 'plugin:guard:probe · stdio'
keys "$writer" Enter
see "$writer" '^❯$'
submit "$writer" 'cedar orchard'
see "$writer" "$SUMMARY_TURN1"
[ -f "$work/ran" ] || { fail 'initial Stop hook did not run'; exit 1; }
rm "$work/ran"
submit "$writer" /mcp
see "$writer" 'plugin:guard:probe · ✔ connected · 1 tool'
see "$writer" 'orchard · ✔ connected · 1 tool'
expect_has "$frame" -F 'legacy · ◯ disabled' 'ordinary review cleared a legacy disable'
keys "$writer" C-c
see "$writer" '^❯$'
launch -n -c "$work" "$visitor" 135 43 "env $CFG_ENV_NOHIST ALTER_ZERO_CONFIG_DIR=$SMOKE_TMP/visitor $BIN_ABS"
see "$visitor" '^❯$'
keys "$visitor" Left
see "$visitor" 'cedar orchard +Ready'
keys "$visitor" Down Enter
see "$visitor" "$SUMMARY_TURN1"
keys "$writer" Left n
see "$writer" '^❯$'
submit "$writer" '!echo birch'
see "$writer" '⎿  birch'

# Both managers connected to the same project entry. Disable it in birch;
# returning to cedar must not revive a connection or a tool from it.
submit "$writer" /mcp
see "$writer" '❯ orchard · ✔ connected · 1 tool'
keys "$writer" Enter
see "$writer" '3\. Disable'
keys "$writer" 3
see "$writer" 'Status: +◯ disabled'
keys "$writer" Escape
see "$writer" 'legacy · ◯ disabled'
keys "$writer" 2
see "$writer" 'Legacy MCP Server'
# A failed save must leave the legacy switch in place and Enable available
# for retry. Exercise both writes, repairing each fixture before retrying.
for file in trust.json mcp.json; do
	mv "$SMOKE_CFG/$file" "$SMOKE_TMP/saved-$file"
	printf '{\n' >"$SMOKE_CFG/$file"
	keys "$writer" Enter
	see "$writer" "Couldn't enable legacy — check $file"
	expect_has "$frame" -E 'Status: +◯ disabled' "failure saving $file turned the server on"
	expect_has "$frame" -F '1. Enable' "failure saving $file lost the retry"
	expect_file_has "$SMOKE_CFG/$file" -xF '{' 'malformed file was overwritten'
	mv "$SMOKE_TMP/saved-$file" "$SMOKE_CFG/$file"
	expect_file_has "$SMOKE_CFG/mcp.json" -F 'legacy' "failure saving $file cleared the old switch"
done
keys "$writer" Enter
see "$writer" 'Status: +✔ connected'
expect_file_lacks "$SMOKE_CFG/mcp.json" -F 'legacy' 'Enable left the legacy disable on disk'
keys "$writer" C-c
see "$writer" '^❯$'

# Revoke in the new chat. The first one must obey *while still parked*.
submit "$writer" /hooks
see "$writer" '1 hook configured'
keys "$writer" 9 1
see "$writer" 'Enter to stop trusting'
keys "$writer" Enter
see "$writer" 'Hook no longer trusted'
keys "$writer" C-c
see "$writer" '^❯$'
submit "$visitor" 'another cedar turn'
see "$visitor" "$SUMMARY_TURN2"
[ ! -f "$work/ran" ] || fail 'parked writer executed a revoked hook on a new turn'

# A successful disable in the foreground must remove the tool from both
# chats. The first chat's already open catalog must not offer a stale toggle.
submit "$visitor" /plugins
see "$visitor" '→ guard +✔ enabled'
submit "$writer" /plugins
see "$writer" '→ guard +✔ enabled'
keys "$writer" Space
wait_file 5 "$SMOKE_CFG/plugins.json" -F '"disabled"' || fail 'disable not saved'
# The write precedes the worker's answer. Wait for the other chat to adopt it.
see "$visitor" '→ guard +◯ disabled'
keys "$writer" C-c
see "$writer" '^❯$'
submit "$writer" /mcp
see "$writer" 'orchard · ◯ disabled'
expect_lacks "$frame" -F 'plugin:guard:probe' 'the disabled plugin still offers its server'
# Project enablement still works in a parked chat. The old approval must
# not cover a changed server. Only the original can approve its new entry.
pending_servers() {
	printf '{"mcpServers":{"probe":{"command":"sh","args":["${CLAUDE_PLUGIN_ROOT}/server.sh","%s"]},"waiting":{"command":"sh","args":["${CLAUDE_PLUGIN_ROOT}/server.sh"]}}}\n' "$1" >"$plugin/.mcp.json"
}
pending_servers first-choice
keys "$visitor" Space
see "$visitor" 'Finish the review in the original terminal'
see "$writer" 'plugin:guard:probe · ⚠ awaiting review'
# Open just this pending server in the other chat. Cancel the private
# review without answering either entry or dismissing the manager.
keys "$writer" 3
see "$writer" '1\. Review'
keys "$writer" Enter
see "$writer" 'first-choice'
expect_lacks "$frame" -F 'plugin:guard:waiting' 'Review opened an unrelated pending server'
keys "$writer" C-c
see "$writer" '1\. Review'
expect_has "$frame" -F '⚠ awaiting review' 'cancelling review enabled the server'
keys "$writer" C-c
see "$writer" '^❯$'
# The review in cedar is still about "first-choice". Replace the same named
# entry and reload both managers by toggling an unrelated plugin in birch.
pending_servers replacement
submit "$writer" /plugins
see "$writer" '→ guard +✔ enabled'
# An unrelated change can expose an edit to a local package. Even if
# its first read fails, the edit must still get a review on recovery.
mv "$plugin" "$SMOKE_TMP/edited" || { fail 'could not hide edited guard'; exit 1; }
keys "$writer" Down Space
see "$visitor" 'spare +◯ disabled'
expect_has "$frame" -E 'guard +✘ not loaded' 'the partial read was not observed'
mv "$SMOKE_TMP/edited" "$plugin" || { fail 'could not restore edited guard'; exit 1; }
# Only the changed definition needs a new decision. Leave it pending in
# birch; the original review still open in cedar must not approve it.
see "$writer" 'replacement'
expect_lacks "$frame" -F 'plugin:guard:waiting' 'unchanged pending server was asked about again'
keys "$writer" C-c
see "$writer" '→ spare +◯ disabled'
keys "$writer" C-c
see "$writer" '^❯$'
# Keep birch resident without granting another keyboard access to the review.
second="${S}_second"
launch -n -c "$work" "$second" 135 43 "env $CFG_ENV_NOHIST ALTER_ZERO_CONFIG_DIR=$SMOKE_TMP/visitor $BIN_ABS"
see "$second" '^❯$'
keys "$second" Left
see "$second" 'echo birch +Ready'
keys "$second" / b i r c h
see "$second" '› ○ .*birch +Ready'
keys "$second" Enter
see "$second" '⎿  birch'
keys "$writer" Left
see "$writer" 'cedar orchard +Ready'
keys "$writer" Down Enter
see "$writer" 'plugin:guard:probe · stdio|1 new hook found'
if has "$frame" -F '1 new hook found'; then
	fail 'a server change offered to trust an unrelated revoked hook again'
	keys "$writer" Escape
fi
see "$writer" 'first-choice'
keys "$writer" Enter
see "$writer" 'replacement|→ guard +✔ enabled'
if has "$frame" -F 'replacement'; then
	[ ! -e "$plugin/started" ] || fail 'replacement ran before it was approved'
	keys "$writer" Enter
else
	fail 'confirming the old command bypassed review of its replacement'
fi
# The visitor already sees the enabled row underneath the private review.
# Only the writer's return to the page proves that Enter took effect.
see "$writer" '→ guard +✔ enabled'
keys "$writer" C-c
see "$visitor" '^❯$'
submit "$writer" /mcp
see "$writer" 'plugin:guard:probe · ✔ connected · 1 tool'
expect_has "$frame" -F 'orchard · ◯ disabled' 'cedar kept its project server after birch disabled it'
see "$writer" 'legacy · (✔ connected|◯ disabled)'
expect_has "$frame" -F 'legacy · ✔ connected' 'cedar kept the legacy disable after birch enabled it'
see "$writer" 'plugin:guard:waiting · ✔ connected'
[ -f "$plugin/started" ] || fail 'the reviewed replacement did not start'
keys "$writer" C-c
see "$writer" '^❯$'

# Fail the registry write after it has been read. The symlink target fits
# in one filename, but the longer temporary name beside it cannot. Neither
# chat should lose the plugin or keep a live tool over a missing package.
registry="$SMOKE_CFG/plugins.json"
data="$SMOKE_CFG/plugins/data/demo/guard"
mkdir -p "$data"
printf 'saved\n' >"$data/keep"
submit "$writer" /plugins
see "$writer" '→ guard +✔ enabled'
keys "$writer" Enter 2
see "$writer" 'Uninstall guard\?'
original="$(cksum <"$registry")"
long="$SMOKE_CFG/$(printf '%0255d' 0)"
mv "$registry" "$long" && ln -s "$long" "$registry" || { fail 'could not set up failing registry write'; exit 1; }
keys "$writer" Enter
see "$writer" 'could not save plugins.json'
[ "$(cksum <"$registry")" = "$original" ] || fail 'failed uninstall changed the registry'
[ -f "$plugin/started" ] && [ -f "$plugin/.mcp.json" ] || fail 'failed uninstall lost the installed package'
expect_file_has "$data/keep" -xF saved 'failed uninstall lost the plugin data'
rm "$registry" && mv "$long" "$registry" || { fail 'could not restore registry'; exit 1; }
keys "$writer" C-c
see "$writer" '^❯$'
submit "$writer" /mcp
see "$writer" 'plugin:guard:probe · ✔ connected · 1 tool'
keys "$writer" C-c
see "$writer" '^❯$'
keys "$writer" Left
see "$writer" 'echo birch +Ready'
keys "$writer" Down Enter
see "$writer" '⎿  birch'
submit "$writer" /mcp
see "$writer" 'plugin:guard:probe · ✔ connected · 1 tool'
# The joined keyboard changes the project switch, not the private manager.
submit "$visitor" /plugins
see "$visitor" '→ guard +✔ enabled'
keys "$visitor" Space
see "$writer" '^  2 servers$'
expect_has "$frame" -F 'orchard · ◯ disabled' 'the project decision did not survive plugin reload'
expect_lacks "$frame" -F 'plugin:guard:probe' 'disabled server survived a focus switch'

# Birch enables a changed server. Hold its worker at the registry read,
# already owning the lock, while cedar starts a catalog-only retry (203).
keys "$writer" C-c
see "$writer" '^❯$'
pending_servers birch-only
submit "$writer" /plugins
see "$writer" '→ guard +◯ disabled'
see "$visitor" '→ guard +◯ disabled'
lock="$SMOKE_CFG/.plugins.lock"
mv "$registry" "$SMOKE_TMP/published" && mkfifo "$registry" || { fail 'no registry gate'; exit 1; }
(
	touch "$SMOKE_TMP/reading"
	poll 30 test -f "$SMOKE_TMP/release" && cat "$registry"
) >"$registry" &
gate=$!
smoke_on_exit "[ -f '$SMOKE_TMP/release' ] || kill $gate"
keys "$writer" Space
poll 5 test -f "$SMOKE_TMP/reading" || { fail 'enable did not reach the registry'; exit 1; }
mv -f "$SMOKE_TMP/published" "$registry" || { fail 'could not restore registry'; exit 1; }
mv "$lock" "$SMOKE_TMP/original" && mkdir "$lock" || { fail 'could not break the lock'; exit 1; }
keys "$writer" C-c
see "$writer" '^❯$'
keys "$visitor" Down Space
see "$visitor" "Couldn't reload plugins .*\.plugins\.lock"

# The closed page's toast proves the loop has folded the successful job
# into cedar's wait. Repair must refresh both chats but ask only birch.
touch "$SMOKE_TMP/release"
wait "$gate" || fail 'could not supply the registry'
see "$writer" 'Enabled guard in this directory'
# The lock recovers before the package. The reader should keep the
# committed enable pending, not lose birch's review to the failed read.
mv "$plugin" "$SMOKE_TMP/aside" || { fail 'could not hide guard'; exit 1; }
rmdir "$lock" || { fail 'could not repair the lock'; exit 1; }
see "$visitor" 'guard +✘ not loaded'
see "$writer" 'Plugin not loaded: guard@demo'
mv "$SMOKE_TMP/aside" "$plugin" || { fail 'could not restore guard'; exit 1; }
# No keyboard action or registry write: the pending read itself retries.
see "$visitor" 'guard +✔ enabled'
expect_lacks "$frame" -F 'Finish the review in the original terminal' 'the catalog reader stole the private review'
see "$writer" 'birch-only'
expect_lacks "$frame" -F 'plugin:guard:waiting' 'the deferred reload re-asked about an unchanged server'
keys "$writer" C-c
see "$writer" '^❯$'
submit "$writer" /mcp
see "$writer" 'plugin:guard:probe · ⚠ awaiting review'
