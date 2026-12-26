#!/usr/bin/env bash
# Phase 207 — finished background shells, back after a quit

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# FINISHED BACKGROUND SHELLS, SAVED AND RESUMED (docs/tools/background.md
# *Finished shells*). The list counts them on its last row, whose page lists
# them, and it opens only while a shell runs, which is all the footer counts. A
# command that failed in the background and a server still running as the app
# quits are both on that page once the conversation is continued and another
# server is up: the first as it ended, the second as stopped, each with how
# long it ran and what it had printed. Each has one record in the rollout,
# which a quit adds without moving the file's time (`--continue` goes by it),
# and a second quit records its own server and neither of them again.
S207="${S}_shellresume"
SR_SESSIONS="$(mktemp -d "$SMOKE_TMP/shellresume.XXXXXX")"
SR_WORK="$(work_dir)"
SR_APP="env $CFG_ENV_NOHIST ALTER_ZERO_SESSIONS_DIR=$SR_SESSIONS ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN_ABS"
cat >"$SR_WORK/build.sh" <<'EOS'
echo compiling
sleep 2
echo error: the parser is broken
exit 3
EOS
cat >"$SR_WORK/serve.sh" <<'EOS'
echo listening on 3000
sleep 300
EOS

# The model row with no shell on it, whatever is pinned at its right.
SR_NO_COUNT='^  ◆ dummy_model_name( {2,}|$)'
# Start `!sh SCRIPT` and move it to the background with Ctrl+B.
in_background() {
	submit "$S207" "!sh $1"
	wait_for 5 "$S207" -F "Running…" || fail "$1 never started"
	keys "$S207" C-b
	wait_for 5 "$S207" -E '· 1 shell( {2,}|$)' || fail "the footer does not count $1"
}
sr_quit() {
	keys "$S207" C-c C-c
	wait_gone 10 "$S207" || fail "the app did not quit"
	tmux kill-session -t "$S207" 2>/dev/null
}

launch -c "$SR_WORK" "$S207" 90 30 "$SR_APP"
in_background build.sh
wait_for 10 "$S207" -F 'Background command "sh build.sh" failed' || fail "the build never finished"
wait_for 5 "$S207" -E "$SR_NO_COUNT" || fail "the footer counts a shell with none running"
in_background serve.sh
# The list opens on the one that runs, over the row that counts the other.
keys "$S207" Down
keys "$S207" Enter
sr_live="$(wait_pane 5 "$S207" -F "Background shells")"
dump "the list with one running and one finished" "$sr_live"
expect_has "$sr_live" -E '^  1 running$' "the list does not count the server"
expect_has "$sr_live" -E '^  ❯ sh serve\.sh +[0-9]+s$' "the server is not the highlighted row"
expect_has "$sr_live" -E '^    Earlier in this session \(1\)$' "the list does not count the finished build"
# That row leads to the build, and back; the server's page shows it has started.
keys "$S207" Down
wait_for 5 "$S207" -E '^    Last: sh build\.sh · exit 3 · ' || fail "the row does not say how the build ended"
keys "$S207" Enter
wait_for 5 "$S207" -E '^  ❯ sh build\.sh +[0-9]+s +✘ exit 3$' || fail "Enter did not open the finished shells"
keys "$S207" Left
wait_for 5 "$S207" -F "❯ Earlier in this session (1)" || fail "← did not go back to the row"
keys "$S207" Up
keys "$S207" Enter
wait_for 5 "$S207" -F "listening on 3000" || fail "the server's page does not show its output"
keys "$S207" Escape

# The quit stops the server and records it, and leaves the file's time alone.
sr_rollout="$(find "$SR_SESSIONS" -type f -name 'rollout-*.jsonl' | head -1)"
wait_file 5 "${sr_rollout:-/nonexistent}" -F '"type":"background_shell"' ||
	fail "the rollout has no record of the shell that finished"
touch -t 202401020304 "$sr_rollout" "$SMOKE_TMP/then"
sr_quit
sr_records="$(grep -F '"type":"background_shell"' "$sr_rollout")"
dump "the rollout's shells" "$sr_records"
expect_eq "$(printf '%s\n' "$sr_records" | grep -c .)" "2" "the rollout should hold one record a shell"
expect_has "$(printf '%s\n' "$sr_records" | sed -n 1p)" -F '"exit_code":3' "the first record is not the failed build"
expect_has "$(printf '%s\n' "$sr_records" | sed -n 2p)" -F '"killed":true' "the second record is not the server the quit stopped"
if [ "$sr_rollout" -nt "$SMOKE_TMP/then" ]; then
	fail "the quit's record moved the conversation's time"
fi

# --continue: nothing runs, so the footer counts nothing. With another server
# up the list opens, and its last row leads to both, the newest first.
launch -c "$SR_WORK" "$S207" 90 30 "$SR_APP --continue"
wait_for 10 "$S207" -E "$SR_NO_COUNT" || fail "the footer counts a shell with none running"
in_background serve.sh
keys "$S207" Down
keys "$S207" Enter
sr_again="$(wait_pane 5 "$S207" -F "Background shells")"
dump "the list after a continue, with another server up" "$sr_again"
expect_has "$sr_again" -E '^  1 running$' "the list does not count the new server"
expect_has "$sr_again" -E '^    Earlier in this session \(2\)$' "the list does not count the shells that came back"
keys "$S207" Down
wait_for 5 "$S207" -E '^    Last: sh serve\.sh · stopped · ' || fail "the row does not say how the first server ended"
keys "$S207" Enter
sr_list="$(wait_pane 5 "$S207" -F "2 shells finished")"
dump "the finished shells after a continue" "$sr_list"
expect_has "$sr_list" -E '^  2 shells finished$' "their page should count two"
expect_has "$sr_list" -E '^  ❯ sh serve\.sh +[0-9]+s +✘ stopped$' "the server is not first, as stopped"
expect_has "$sr_list" -E '^    sh build\.sh +[0-9]+s +✘ exit 3$' "the failed build is not under it"
keys "$S207" Enter
sr_server="$(wait_pane 5 "$S207" -F "Shell details")"
dump "the stopped server's page" "$sr_server"
expect_has "$sr_server" -E '^  ✘ Stopped after [0-9]+s · ' "the server's page does not say it was stopped"
expect_has "$sr_server" -F "listening on 3000" "the server's page lost its output"
expect_lacks "$sr_server" -F "x to stop" "a finished shell offers x to stop"
keys "$S207" Left
wait_for 5 "$S207" -F "Earlier in this session" || fail "← did not go back to their page"
keys "$S207" Down
keys "$S207" Enter
sr_build="$(wait_pane 5 "$S207" -F "Exit 3 after")"
dump "the failed build's page" "$sr_build"
expect_has "$sr_build" -F "error: the parser is broken" "the build's page lost its output"
keys "$S207" Escape

# This quit stops the second server, and records that one alone.
sr_quit
expect_eq "$(grep -cF '"type":"background_shell"' "$sr_rollout")" "3" "the second quit should add one record, its own server's"
