#!/usr/bin/env bash
# Phase 194 — switch live chats mid-turn and finish each in the other one's background
#
# One terminal, one checkout, two recorders (docs/agents/agent-center.md).
# Give each chat a first prompt for its row, then a real `!` turn that cannot
# finish until released. Its result is NOT in the command. Require that result
# on disk while the other chat still owns the screen, before even pressing ←.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

S194="${S}_livechats"
W194="$(work_dir)"

# Keep the gates one level above ~/work, out of reach of any checkpoint
# restore. mkdir also makes a replay of a parked command fail. Release any
# detached waiter on early exit, even with SMOKE_KEEP.
cat >"$SMOKE_HOME/gate" <<'SH'
mkdir "../$1.started" || exit 1
while [ -f "../$1.hold" ]; do sleep 0.1; done
printf 'finished-%s' "$1"
SH
touch "$SMOKE_HOME/cedar.hold" "$SMOKE_HOME/willow.hold"
smoke_on_exit 'rm -f "$SMOKE_HOME/cedar.hold" "$SMOKE_HOME/willow.hold"'

# Identify the files by the original user messages, not completion order.
l194_seed() {
	submit "$S194" "$1 table"
	wait_summaries 20 "$S194" 1 -S -80 >/dev/null || fail "the $1 table never settled"
}
l194_file() { grep -lF "\"text\":\"$1 table\"" "$SMOKE_SESSIONS"/*/*/*/rollout-*.jsonl; }
l194_start() {
	submit "$S194" "!sh ../gate $1"
	poll 5 test -d "$SMOKE_HOME/$1.started" || fail "the $1 command did not start"
	wait_for 5 "$S194" -F '⎿  Running…' || fail "the $1 command is not live inline"
}

# Don't accept Inactive 0 from the frame before the saved-chat scan lands.
l194_listed() {
	center="$(pane "$S194")"
	has "$center" -E "$1" && lacks "$center" -F 'Loading saved chats'
}
l194_pair() {
	local mark='●'
	if [[ $3 == Ready ]]; then mark='○'; fi
	keys "$S194" Left
	poll 5 l194_listed "^ +$mark $2 table +$3" || fail "the parked $2 chat was not $3"
	dump "← from $1 — $2 $3" "$center"
	expect_has "$center" -E "› ● Main · $1 table +Working" "$1 is not still Working on Main"
	expect_has "$center" -F 'All 2' "expected only the two live chats"
	expect_has "$center" -F 'Inactive 0' "a live recording was also listed as saved"
}

# A center switch to a saved row must NOT do /resume's file restore. Use a
# real recorded checkpoint, only in this phase's throwaway work directory.
printf 'original\n' >"$W194/work.txt"
CK194="ALTER_ZERO_CHECKPOINTS=1 ALTER_ZERO_CHECKPOINTS_DIR=$SMOKE_TMP/checkpoints"
launch -c "$W194" "$S194" 140 48 "env $CFG_ENV_NOHIST $CK194 ALTER_ZERO_CONTEXT_WINDOW=100000 ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS ALTER_ZERO_CHUNK_DELAY_MS=2 $BIN_ABS"
l194_seed cedar
cedar="$(l194_file cedar)"
wait_file 5 "$cedar" -E '"type":"checkpoint".*"after":[1-9]' || fail "cedar has no turn-end checkpoint to test against"
submit "$S194" /clear
wait_for 5 "$S194" -F ' 0/100k (0%)' || fail "/clear did not leave cedar"
printf 'later edit\n' >"$W194/work.txt"
keys "$S194" Left
wait_for 5 "$S194" -E 'cedar table +Inactive' || fail "cedar was not saved"
keys "$S194" Down Enter
opened="$(wait_pane 5 "$S194" -S -80 -- -F '❯ cedar table')" || fail "the center did not reopen cedar"
dump "saved cedar reopened over a later edit" "$opened"
expect_file_has "$W194/work.txt" -xF 'later edit' "the center rewound the checkout to cedar's checkpoint"

# Start B through the center, not /clear or a second process. Without a new
# composer the remaining keys would just operate on A's picker.
l194_start cedar
keys "$S194" Left
first="$(wait_pane 5 "$S194" -E '› ● Main · cedar table +Working')" || fail "← did not show cedar working"
dump "← during cedar's command" "$first"
keys "$S194" n
# Leaving the alternate screen can briefly reveal cedar's footer too.
# Only the new chat has an empty gauge. Check its contents on that frame.
if ! fresh="$(wait_pane 5 "$S194" -F ' 0/100k (0%)')"; then
	dump "n while cedar is working" "$fresh"
	fail "n did not open a new chat while cedar was working"
	exit 1
fi
dump "n — a fresh composer" "$fresh"
expect_lacks "$fresh" -E 'cedar|Running…' "the new chat inherited cedar's turn"
l194_seed willow
willow="$(l194_file willow)"
expect_ne "$willow" "" "willow did not record a conversation"
expect_ne "$willow" "$cedar" "both chats share a rollout"
l194_start willow
l194_pair willow cedar Working
expect_has "$center" -F 'Working 2' "the two commands are not working concurrently"
keys "$S194" Down Enter
again="$(wait_pane 5 "$S194" -S -80 -- -F '⎿  Running…')" || fail "↓ Enter did not return to a running command"
dump "back on cedar with both gates shut" "$again"
expect_has "$again" -F '! sh ../gate cedar' "the running command is not cedar's"
expect_lacks "$again" -F 'willow' "willow leaked into cedar"

# The result must reach the parked writer, not just a child process's pipe.
# Leave the other gate closed until we have visited the finished live row.
l194_finish_parked() {
	local name="$1" file="$2" other="$3" focused
	expect_file_has "$file" -F "\"text\":\"sh ../gate $name\"" "$name's rollout lacks its command"
	expect_file_lacks "$file" -F "finished-$name" "$name already had a result before release"
	rm "$SMOKE_HOME/$name.hold"
	wait_file 10 "$file" -F "\"output\":\"finished-$name\"" || fail "$name did not record its result while parked"
	focused="$(pane "$S194" -S -80)"
	dump "$name finished with $other still focused" "$focused"
	expect_has "$focused" -F "❯ $other table" "the parked completion displaced $other"
	expect_lacks "$focused" -F "$name" "$name's parked turn leaked into $other"
	expect_file_has "$file" -F '"exit_code":0' "$name's shell did not exit successfully"
	expect_file_lacks "$file" -F '"error_kind":"interrupted"' "switching interrupted $name"
	expect_file_lacks "$file" -F "$other" "$other leaked into $name's recording"
}
l194_finish_parked willow "$willow" cedar
l194_pair cedar willow Ready
expect_has "$center" -F 'Working 1' "cedar did not stay busy while willow finished"
expect_has "$center" -F 'Ready 1' "willow did not stay live after completion"
keys "$S194" Down Enter
finished="$(wait_pane 5 "$S194" -S -80 -- -F '⎿  finished-willow')" || fail "willow's parked result was not repainted"
dump "↓ Enter — willow's answer" "$finished"
expect_lacks "$finished" -F 'cedar' "cedar's live turn leaked into willow"
l194_finish_parked cedar "$cedar" willow
expect_file_lacks "$willow" -F 'cedar' "cedar's result reached willow's file"
expect_eq "$(find "$SMOKE_SESSIONS" -name 'rollout-*.jsonl' | wc -l | tr -d ' ')" 2 "switching created a third recording"
