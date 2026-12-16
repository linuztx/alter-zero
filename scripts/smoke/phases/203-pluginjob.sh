#!/usr/bin/env bash
# Phase 203 — plugin completions survive ordinary switches and a locked /resume
# Hold an uninstall at its first registry read. Ctrl+C closes the page and
# requests cancellation, but the worker can still change what all chats load.
. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

chat="${S}_pluginjob"
other="${S}_other"
work="$(work_dir)"
registry="$SMOKE_CFG/plugins.json"
plugin="$SMOKE_CFG/plugins/installed/demo/peach"
see() {
	frame="$(wait_pane 8 "$1" -E "$2")" || { dump "$1" "$frame"; fail "missing $2"; exit 1; }
	dump "$1 — $2" "$frame"
}
seed_plugin() {
	mkdir -p "$plugin/.claude-plugin" "$plugin/skills/greet"
	printf '%s\n' '{"name":"peach"}' >"$plugin/.claude-plugin/plugin.json"
	printf '%s\n' '---' 'name: greet' 'description: Greet the user' '---' 'Say hello.' >"$plugin/skills/greet/SKILL.md"
	printf '%s\n' '{"plugins":{"peach@demo":{}}}' >"$registry"
}
start_uninstall() {
	submit "$chat" /plugins
	see "$chat" '→ peach +✔ enabled'
	keys "$chat" Enter 2
	see "$chat" 'Uninstall peach\?'
	# Opening this FIFO for writing waits for the worker. Once paired, restore
	# the file for the next chat's startup and the worker's subsequent write.
	gate_dir="$(mktemp -d)"
	mv "$registry" "$gate_dir/installed" && mkfifo "$registry" || { fail 'no registry gate'; exit 1; }
	(
		touch "$gate_dir/reading"
		poll 45 test -f "$gate_dir/release" && cat "$registry"
	) >"$registry" &
	gate=$!
	smoke_on_exit "[ -f '$gate_dir/release' ] || kill $gate"
	keys "$chat" Enter
	poll 5 test -f "$gate_dir/reading" || { fail 'worker did not reach the registry'; exit 1; }
	mv -f "$gate_dir/installed" "$registry" || { fail 'could not restore registry'; exit 1; }
	keys "$chat" C-c
	see "$chat" "$FOOTER_RE"
}
finish_uninstall() {
	touch "$gate_dir/release"
	wait "$gate" || fail 'could not supply the registry'
	local empty='{}'
	wait_file 5 "$registry" -xF "${1:-$empty}" || fail 'the uninstall did not finish'
}

hold_store() {
	mkfifo "$gate_dir/unlock"
	python3 - "${1:-$SMOKE_CFG/.plugins.lock}" "$gate_dir" <<'PY' &
import fcntl, os, pathlib, sys
lock, gate = sys.argv[1], pathlib.Path(sys.argv[2])
with (gate / 'next').open('w') as handle:
    fcntl.flock(handle, fcntl.LOCK_EX)
    os.replace(handle.name, lock)
    (gate / 'busy').touch()
    (gate / 'unlock').read_bytes()
PY
	holder=$!
	smoke_on_exit "[ -f '$gate_dir/freed' ] || kill $holder"
	poll 5 test -f "$gate_dir/busy" || { fail 'could not hold the store'; exit 1; }
}
release_store() {
	echo release >"$gate_dir/unlock"
	wait "$holder" || fail 'could not release the store'
	touch "$gate_dir/freed"
}

seed_plugin
launch -n -c "$work" "$chat" 120 36 "$APP_ABS"
see "$chat" '^❯$'
submit "$chat" '!echo orchard'
see "$chat" '⎿  orchard'
start_uninstall
# A local session must not start up while the store is half-placed. The
# overlay still handles Esc and no delayed wake may steal the old composer.
mv "$plugin" "$gate_dir/peach" || { fail 'could not set the package aside'; exit 1; }
keys "$chat" Left n
see "$chat" 'Opening chat…'
keys "$chat" Escape
see "$chat" '⎿  orchard'
mv "$gate_dir/peach" "$plugin" || { fail 'could not restore package'; exit 1; }
finish_uninstall
see "$chat" 'Uninstalled peach'
expect_has "$frame" -F '⎿  orchard' 'a cancelled switch still opened a chat'

# Once the answer lands, another switch can release the idle owner as usual.
keys "$chat" Left n
see "$chat" '^❯$'
keys "$chat" Left
see "$chat" 'echo orchard +Inactive'
tmux kill-session -t "$chat"

# This time the job's owner becomes read-only through /resume, then switches
# back to an existing chat. That chat must stop offering the removed skill.
seed_plugin
launch -n -c "$work" "$chat" 134 40 "$APP_ABS"
see "$chat" '^❯$'
submit "$chat" '!echo parkme'
see "$chat" '⎿  parkme'
launch -n -c "$work" "$other" 134 40 "$APP_ABS"
see "$other" '^❯$'
keys "$other" Left
see "$other" 'echo parkme +Ready'
keys "$other" / p a r k m e
see "$other" '› ○ .*parkme +Ready'
keys "$other" Enter
see "$other" '⎿  parkme'
keys "$chat" Left n
see "$chat" '^❯$'
keys "$other" C-g
see "$other" 'Agent command center'
keys "$other" C-c
see "$other" '^❯$'
submit "$other" '!echo held_elsewhere'
see "$other" '⎿  held_elsewhere'
start_uninstall
submit "$chat" /resume
see "$chat" 'held_elsewhere'
type_text "$chat" held_elsewhere
see "$chat" '› .*held_elsewhere'
keys "$chat" Enter
see "$chat" 'This conversation is open in another app'
keys "$chat" Left
see "$chat" 'echo parkme +Ready'
keys "$chat" Down Enter
see "$chat" '⎿  parkme'
type_text "$chat" '$peach:g'
see "$chat" '→ peach:greet'
finish_uninstall
see "$chat" 'Uninstalled peach'
expect_lacks "$frame" -F '→ peach:greet' 'retained the removed plugin after a locked resume'

# A writer takes the store between a successful removal and the reload.
# Interpose a locked file at the reader's path while the worker still owns
# its original handle, rather than racing the event loop to take the lock.
chat="${S}_busy"
seed_plugin
installed="${plugin%/*}"
for fruit in plum pear; do
	cp -R "$plugin" "$installed/$fruit"
	printf '{"name":"%s"}\n' "$fruit" >"$installed/$fruit/.claude-plugin/plugin.json"
done
printf '%s\n' '{"plugins":{"peach@demo":{},"plum@demo":{}}}' >"$registry"
launch -n -c "$work" "$chat" 120 36 "$APP_ABS"
see "$chat" '^❯$'
start_uninstall
type_text "$chat" '$p'
see "$chat" '→ peach:greet'
expect_has "$frame" -F 'plum:greet' 'unrelated plugin not loaded at startup'
hold_store
finish_uninstall '    "plum@demo": {}'
see "$chat" '→ plum:greet'
expect_lacks "$frame" -F 'peach:greet' 'the removed plugin stayed live during a busy reload'
# Publish a sibling change. No keypress or page reopen should be needed.
printf '%s\n' '{"plugins":{"pear@demo":{},"plum@demo":{}}}' >"$registry"
release_store
see "$chat" 'pear:greet'
expect_has "$frame" -F 'plum:greet' 'lost the unrelated plugin after the deferred reload'

# A different process commits a disable. It has no channel into this loop.
# Opening a local peer waits for the committed tree, never for an event
# from this process. Neither the old peer nor a transient copy is the source.
keys "$chat" Escape C-u
see "$chat" '^❯$'
(cd "$work" && ALTER_ZERO_CONFIG_DIR="$SMOKE_CFG" "$BIN_ABS" plugin disable pear@demo) || {
	fail 'external disable failed'; exit 1;
}
gate_dir="$(mktemp -d)"
hold_store
keys "$chat" Left n
see "$chat" 'Opening chat…'
mkdir -p "$installed/plum/skills/fresh"
printf '%s\n' '---' 'name: fresh' 'description: First available after commit' '---' 'Fresh.' >"$installed/plum/skills/fresh/SKILL.md"
release_store
see "$chat" '^❯$'
type_text "$chat" '$p'
see "$chat" 'plum:fresh'
expect_has "$frame" -F 'plum:greet' 'the new chat lost an unaffected plugin'
expect_lacks "$frame" -F 'pear:greet' 'new chat inherited a plugin disabled by the CLI'

# A real open error, not just contention. Point the lock at a directory
# while the uninstall holds the old handle. A symlink lets hold_store
# atomically replace the broken path with an already locked file.
chat="${S}_repair"
seed_plugin
# Keep the picker open when the last plugin skill disappears.
cp -R "$plugin/skills/greet" "$SMOKE_SKILLS/"
cp -R "$plugin" "${plugin%/*}/pine"
printf '%s\n' '{"name":"pine"}' >"${plugin%/*}/pine/.claude-plugin/plugin.json"
launch -n -c "$work" "$chat" 134 40 "$APP_ABS"
see "$chat" '^❯$'
start_uninstall
type_text "$chat" '$p'
see "$chat" '→ peach:greet'
lock="$SMOKE_CFG/.plugins.lock"
mv "$lock" "$gate_dir/original" && ln -s "$gate_dir" "$gate_dir/target" && ln -s "$gate_dir/target" "$lock" || { fail 'could not break the lock path'; exit 1; }
finish_uninstall
see "$chat" "Couldn't reload plugins .*\.plugins\.lock"
expect_lacks "$frame" -F 'peach:greet' 'the removed plugin stayed live after a lock error'
# Publish a new skill under the repaired lock. No key or second job should
# be needed, and the delayed read must not repeat the uninstall notice.
# Replace only the symlink target, outside the registry directory.
hold_store "$gate_dir/target"
printf '%s\n' '{"plugins":{"pine@demo":{}}}' >"$registry"
release_store
see "$chat" '→ pine:greet'
expect_lacks "$frame" -F 'Uninstalled peach' 'the retry repeated a completed job'

# A managed uninstall commits, then a sibling leaves an unreadable
# registry at the retry. Never confuse a read failure with removing plum.
chat="${S}_registry"
# Use a directory link: replacing its target need not notify a watcher
# on the original directory, even when the watch succeeded.
store="$SMOKE_TMP/store"
ln -s "$SMOKE_CFG/plugins" "$store" || { fail 'no store link'; exit 1; }
registry="$store/plugins.json"
seed_plugin
printf '%s\n' '{"plugins":{"peach@demo":{},"plum@demo":{}}}' >"$registry"
launch -n -c "$work" "$chat" 134 40 "env ALTER_ZERO_PLUGINS_DIR=$store $APP_ABS"
see "$chat" '^❯$'
start_uninstall
type_text "$chat" '$p'
see "$chat" '→ peach:greet'
hold_store "$store/.plugins.lock"
finish_uninstall '    "plum@demo": {}'
see "$chat" 'plum:greet'
see "$chat" 'Uninstalled peach'
expect_lacks "$frame" -F 'peach:greet' 'the removed skill was still available'
printf '{\n' >"$registry"
release_store
see "$chat" "Couldn't reload plugins .*plugins.json"
expect_has "$frame" -F 'plum:greet' 'a damaged registry removed an unrelated skill'
cp -R "$SMOKE_CFG/plugins" "$gate_dir/fixed" || { fail 'no repaired copy'; exit 1; }
printf '%s\n' '{"plugins":{"pine@demo":{},"plum@demo":{}}}' >"$gate_dir/fixed/plugins.json"
python3 - "$store" "$gate_dir/fixed" <<'PYTHON'
import os, sys
link, target = sys.argv[1:]
os.symlink(target, link + '.new')
os.replace(link + '.new', link)
PYTHON
see "$chat" 'pine:greet'
expect_has "$frame" -F 'plum:greet' 'registry repair lost the unrelated skill'

# A free lock is not enough to start a sibling. Keep the original chat
# and the center available until a successful read, before SessionStart.
keys "$chat" Escape C-u
see "$chat" '^❯$'
mv "$registry" "$gate_dir/good"
printf '{\n' >"$registry"
keys "$chat" Left n
see "$chat" "Couldn't open chat .*plugins.json"
mv "$gate_dir/good" "$registry"
# A valid registry alone is no use if a package moved out from under it.
mv "$store/installed/demo/pine" "$gate_dir/pine" || { fail 'no package gate'; exit 1; }
keys "$chat" n
see "$chat" "Couldn't open chat .*pine@demo"
mv "$gate_dir/pine" "$store/installed/demo/pine" || { fail 'no package repair'; exit 1; }
keys "$chat" n
see "$chat" '^❯$'
type_text "$chat" '$p'
see "$chat" 'pine:greet'
expect_has "$frame" -F 'plum:greet' 'the retried open missed a committed plugin'
