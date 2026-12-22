#!/usr/bin/env bash
# Phase 203 — `/name` RUNS A SKILL: listed under the commands, loaded before the model is asked

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# A message that opens with a skill's `/name` runs it
# (docs/input/slash-skills.md). The offline demo shows the keys: the `/`
# palette lists the skills under the commands, Enter fills one in and waits,
# and the message plays the cell ahead of the reply. A provider on the
# loopback then shows what a model is sent: the app's `skill` call and its
# answer, already there in the first request.
plant() { # NAME DESCRIPTION [FRONTMATTER LINE]
	mkdir -p "$SMOKE_SKILLS/$1"
	printf -- '---\nname: %s\ndescription: %s\n%s---\nThe %s steps.\n' \
		"$1" "$2" "${3:+$3$'\n'}" "$1" >"$SMOKE_SKILLS/$1/SKILL.md"
}
plant commit "Commit the staged changes in this repo's style"
plant dataviz "Use when creating any chart, graph, plot or dashboard. Covers palette choice, axes and legends"
plant deploy "Deploy the shop" "disable-model-invocation: true"
plant house-rules "How this team writes code" "user-invocable: false"
plant init "A skill whose name a command has"

# --- The keys, over the offline demo ---
S203="${S}_slash"
launch "$S203" 90 32
# ↑ from the first command wraps to the last row, which is the last skill the
# user may start: one row each, a long description cut at the edge.
type_text "$S203" "/"
wait_for 3 "$S203" -E '^→ /?clear ' || fail "a bare / did not open the palette on its first command"
keys "$S203" Up
palette="$(wait_pane 3 "$S203" -E '^→ /?deploy ')"
dump "the palette's last rows" "$palette"
expect_has "$palette" -E '^  /?quit +Exit' "the commands do not lead the skills"
expect_has "$palette" -E "^  /?commit +\[Skill\] Commit the staged changes in this repo's style$" "the palette does not list a skill with its description"
expect_has "$palette" -E '^  /?dataviz +\[Skill\] Use when creating any chart.*…$' "a long description is not one row cut at the edge"
expect_lacks "$palette" -E '^. /?quit .*Skill' "a command says it is a skill"
expect_has "$palette" -E '^  \(([0-9]+)/\1\)$' "the counter does not count the skills"
# The model's own skill has no row, and a command keeps its name.
type_text "$S203" "house"
wait_for 3 "$S203" -F "No matching commands" || fail "/house lists a skill only the model may start"
keys "$S203" C-u
type_text "$S203" "/init"
init_row="$(wait_pane 3 "$S203" -F "(1/1)")"
expect_lacks "$init_row" -F "A skill whose name a command has" "a skill took a command's name"
# A command comes before a skill, so what /com and Enter ran before there were
# skills, they still run.
keys "$S203" C-u
type_text "$S203" "/com"
wait_for 3 "$S203" -F "(1/2)" || fail "/com does not find the command and the skill"
keys "$S203" Enter
wait_for 3 "$S203" -F "Nothing to compact" || fail "/com and Enter did not run /compact"
# A typo stays in the box.
type_text "$S203" "/comit"
wait_for 3 "$S203" -F "No matching commands" || fail "/comit matches something"
keys "$S203" Enter
sleep 0.3
typo="$(pane "$S203")"
expect_has "$typo" -E '^❯ /comit$' "a mistyped command left the box"
expect_lacks "$typo" -F "esc to interrupt" "a mistyped command was sent"
# Enter on a skill's row fills in its name and waits for the rest.
keys "$S203" C-u
type_text "$S203" "/dat"
wait_for 3 "$S203" -F "(1/1)" || fail "/dat does not find the dataviz skill"
keys "$S203" Enter
filled="$(wait_pane 3 "$S203" -E '^❯ /dataviz *$')"
dump "after Enter on the skill's row" "$filled"
expect_has "$filled" -E '^❯ /dataviz *$' "Enter did not fill in the skill's name"
expect_lacks "$filled" -F "esc to interrupt" "Enter on a skill's row sent it"
expect_has "$filled" -F "dummy_model_name" "the palette did not close once the name was in"
# One more, for below: the turn finds it as it starts.
plant retired "A skill deleted before it is sent"
submit "$S203" "chart the visits"
turn="$(wait_summaries 24 "$S203" 1 -S -80)" || fail "the skill's turn never settled"
dump "the turn a /name opened" "$turn"
row_of() { grep -nF -m1 -- "$1" <<<"$turn" | cut -d: -f1; }
said="$(row_of '❯ /dataviz chart the visits')"
cell="$(row_of '● Skill(dataviz)')"
reply="$(row_of 'The green line above came first')"
if ! [ "${said:-0}" -gt 0 ] || ! [ "${cell:-0}" -gt "$said" ] || ! [ "${reply:-0}" -gt "$cell" ]; then
	fail "the message, the skill's cell and the reply are not in that order (rows '$said', '$cell', '$reply')"
fi
expect_has "$turn" -F "Successfully loaded skill" "the skill's cell has no loaded row"
# The skill itself was read, not a script's idea of one.
keys "$S203" C-d
wait_for 3 "$S203" -F "The dataviz steps." || fail "ctrl+d does not show the skill's own instructions"
keys "$S203" C-d
wait_for 3 "$S203" -F "dummy_model_name" || fail "ctrl+d did not close"
# One that is gone by the time its message is sent stops the turn there.
type_text "$S203" "/reti"
wait_for 3 "$S203" -E '^→ /?retired +\[Skill\] A skill deleted' || fail "the palette does not list the new skill"
keys "$S203" Enter
wait_for 3 "$S203" -E '^❯ /retired *$' || fail "Enter did not fill in the new skill's name"
rm -r "$SMOKE_SKILLS/retired"
submit "$S203" "it"
retired="$(wait_pane 5 "$S203" -F "Failed to load the skill retired")" || fail "a deleted skill's message was sent"
dump "a skill that was gone" "$retired"
expect_has "$retired" -F "so the model wasn't asked: no skill you" "the notice does not say why"
expect_lacks "$retired" -F "esc to interrupt" "the turn went on without the skill"
# A path is a message, though it opens with a slash.
submit "$S203" "/etc/hosts"
wait_for 5 "$S203" -F "esc to interrupt" || fail "a path was not sent"
expect_has "$(pane "$S203")" -E '^❯ /etc/hosts' "the path is not in the transcript"
keys "$S203" Escape
turn_over() { ! pane_has "$S203" -F "esc to interrupt"; }
poll 5 turn_over || fail "the turn did not stop"
# A mention asks the model, so the user's own skill is not offered as one.
# (Esc before any reply put the path back in the box.)
keys "$S203" C-u
type_text "$S203" '$'
mentions="$(wait_pane 3 "$S203" -E '^→ \$commit ')"
dump "the \$ band" "$mentions"
expect_has "$mentions" -E '^  \$house-rules ' "\$ does not list the model's own skill"
expect_lacks "$mentions" -F 'deploy' "\$ offers a skill the model may not start"
# The same skill, in the same place in both lists: only the `/` one, which
# also lists commands, has to say it is a skill.
expect_has "$palette" -E '^  /dataviz {17}\[Skill\] Use when' "the palette's descriptions left their column"
expect_has "$mentions" -E '^  \$dataviz {17}Use when' "\$ does not put a description where the palette does"
tmux kill-session -t "$S203" 2>/dev/null

# --- The requests, against a provider on the loopback ---
WORK="$(work_dir shop)"
echo "Milk, bread." >"$WORK/notes.txt"
python3 - "$SMOKE_TMP" "$WORK/notes.txt" "$SMOKE_SKILLS" <<'PY' &
import itertools, json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

root, notes, skills = Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3])
requests = itertools.count(1)
script = [
    ("skill", {"name": "deploy"}), "I left the deploy to you.",
    "Deployed to staging.",
    ("read", {"path": notes}), "Committed the notes.",
    "Wrote you a release skill.", "Released.",
    "Committed it all.",
]

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        self.reply(b'{"data":[{"id":"stub-model"}]}', "application/json")

    def do_POST(self):
        body = self.rfile.read(int(self.headers["content-length"]))
        n = next(requests)
        with (root / "requests.jsonl").open("ab") as log:
            log.write(body.replace(b"\n", b" ") + b"\n")
        if n > len(script):
            self.send_error(400, "Unexpected request")
            return
        # Held until the message that steers this turn is in its queue.
        deadline = time.monotonic() + 20
        while n == 4 and not (root / "steered").exists():
            if time.monotonic() >= deadline:
                self.send_error(400, "Nothing was steered")
                return
            time.sleep(0.05)
        # The skill this turn is asked for, there before the turn ends.
        if n == 6:
            (skills / "release").mkdir()
            (skills / "release" / "SKILL.md").write_text(
                "---\nname: release\ndescription: Release the shop\n---\nThe release steps.\n")
        step = script[n - 1]
        if isinstance(step, tuple):
            name, args = step
            call = {"index": 0, "id": f"model_{n}", "type": "function",
                    "function": {"name": name, "arguments": json.dumps(args)}}
            delta, reason = {"tool_calls": [call]}, "tool_calls"
        else:
            delta, reason = {"content": step}, "stop"
        frames = [{"choices": [{"delta": delta}]},
                  {"choices": [{"delta": {}, "finish_reason": reason}]}]
        data = "".join(f"data: {json.dumps(frame)}\n\n" for frame in frames)
        self.reply((data + "data: [DONE]\n\n").encode(), "text/event-stream")

    def reply(self, data, kind):
        self.send_response(200)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_args):
        pass

server = ThreadingHTTPServer(("127.0.0.1", 0), Stub)
(root / "port").write_text(str(server.server_port))
server.serve_forever()
PY
smoke_on_exit kill "$!"
if ! wait_file 5 "$SMOKE_TMP/port" -E '^[0-9]+$'; then
	fail "the loopback provider never started"
	exit 1
fi
cat >"$SMOKE_TMP/providers.toml" <<TOML
[providers.stub]
name = "Stub"
[providers.stub.kwargs]
api_base = "http://127.0.0.1:$(cat "$SMOKE_TMP/port")/v1"
TOML
STUB_ENV="NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in"
# request N — the Nth request in a line a message: its role, then the calls it
# makes, or the text it holds, a tool's result behind the id it answers.
request() {
	python3 - "$SMOKE_TMP/requests.jsonl" "$1" <<'PY'
import json, sys
body = json.loads(open(sys.argv[1]).read().splitlines()[int(sys.argv[2]) - 1])
for message in body["messages"]:
    text = message.get("content") or ""
    if not isinstance(text, str):
        text = " ".join(part.get("text", "") for part in text)
    calls = [f'{c["id"]} {c["function"]["name"]} {c["function"]["arguments"]}'
             for c in message.get("tool_calls") or []]
    answers = [message["tool_call_id"]] if "tool_call_id" in message else []
    print(message["role"], *calls, *answers, " ".join(text.split()))
PY
}

S203B="${S}_slash_wire"
launch -c "$WORK" "$S203B" 100 40 "env $STUB_ENV $BIN_ABS"
# The model is not told of the user's own skill, and its call for it is
# refused with what the user would type.
submit "$S203B" "is the shop ready?"
wait_summaries 10 "$S203B" 1 -S -80 >/dev/null || fail "the first turn never settled"
listing="$(request 1)"
expect_has "$listing" -F -- "- commit: Commit the staged changes" "the model is not told of a skill it may start"
expect_lacks "$listing" -F "deploy" "the model is told of a skill only the user may start"
expect_has "$(request 2 | tail -1)" -F "tool model_1 Only the user can start the skill deploy, by sending /deploy." "the model's own call for the user's skill was not refused"
# The user's message starts it: one request, the call and the instructions in it.
submit "$S203B" "/deploy to staging"
wire="$(wait_summaries 10 "$S203B" 2 -S -80)" || fail "the /deploy turn never settled"
dump "a skill started against a provider" "$wire"
expect_has "$wire" -F "● Skill(deploy)" "the started skill has no cell"
expect_has "$wire" -F "● Deployed to staging." "the model's reply is missing"
started="$(request 3 | tail -3)"
dump "what the first request of /deploy ends on" "$started"
call_id="$(sed -nE 's/^assistant (app[0-9A-Za-z]{6}) skill \{"name": ?"deploy"\} *$/\1/p' <<<"$started")"
[ -n "$call_id" ] || fail "the request holds no skill call of the app's"
expect_has "$started" -E '^user /deploy to staging$' "the message did not stay as it was typed"
expect_has "$started" -E "^tool $call_id Base directory for this skill: .*/deploy The deploy steps\." "the skill's instructions do not answer the app's call"
# A message sent into a running turn starts its skill there, behind it.
submit "$S203B" "read notes.txt"
wait_file 5 "$SMOKE_TMP/requests.jsonl" -F "read notes.txt" || fail "the third turn never started"
submit "$S203B" "/commit the notes"
wait_for 5 "$S203B" -E '^  ❯ /commit the notes' || fail "the message was not handed to the running turn"
touch "$SMOKE_TMP/steered"
steered="$(wait_summaries 10 "$S203B" 3 -S -80)" || fail "the steered turn never settled"
dump "a skill steered into a running turn" "$steered"
expect_has "$steered" -F "● Skill(commit)" "the steered message ran no skill"
mapfile -t tail5 < <(request 5 | tail -5 | cut -c1-60)
printf '%s\n' "${tail5[@]}"
expect_has "${tail5[0]}" -E '^assistant model_4 read ' "the turn's own call is not where the message found it"
expect_has "${tail5[2]}" -E '^user /commit the notes$' "the steered message does not follow the round it came in on"
expect_has "${tail5[3]}" -E '^assistant app[0-9A-Za-z]{6} skill ' "the app's call does not follow the steered message"
expect_has "${tail5[4]}" -E '^tool app[0-9A-Za-z]{6} Base directory' "the steered skill was not answered"
# What was sent stays as it was: a request opens on every byte of the last.
python3 - "$SMOKE_TMP/requests.jsonl" <<'PY' || fail "a later request rewrote an earlier one"
import json, sys
sent = [json.loads(line)["messages"] for line in open(sys.argv[1])]
for n, (before, after) in enumerate(zip(sent, sent[1:]), 1):
    if after[:len(before)] != before:
        sys.exit(f"request {n + 1} does not open on request {n}")
PY
# A skill written while a turn runs is there to run once it ends: asking for
# one and then trying it is the first thing its author does. (After the check
# above, since a new skill changes the listing every request opens on.)
submit "$S203B" "write me a release skill"
wait_summaries 10 "$S203B" 4 -S -80 >/dev/null || fail "the turn that wrote a skill never settled"
type_text "$S203B" "/rel"
wait_for 3 "$S203B" -E '^→ /?release +\[Skill\] Release the shop$' || fail "the palette does not list the skill the turn wrote"
keys "$S203B" C-u
submit "$S203B" "/release"
wait_summaries 10 "$S203B" 5 -S -80 >/dev/null || fail "the new skill's own turn never ran"
expect_has "$(request 7 | tail -1)" -E '^tool app[0-9A-Za-z]{6} Base directory .*/release The release steps\.' "the skill the turn wrote was not started by its name"
tmux kill-session -t "$S203B" 2>/dev/null

# Headless, a prompt is a message like any other, and what is piped in follows
# it, so the name still opens the message (docs/cli/headless.md).
# shellcheck disable=SC2086  # the environment is a list of assignments
answer="$(cd "$WORK" && env $STUB_ENV "$BIN_ABS" -p "/commit everything" <<<"+Eggs.")"
expect_eq "$answer" "Committed it all." "the headless run's answer"
headless="$(request 8 | tail -3)"
expect_has "$headless" -E '^user .*/commit everything <stdin> \+Eggs\. </stdin>$' "the piped input is not in the headless message"
expect_has "$headless" -E '^assistant app[0-9A-Za-z]{6} skill \{"name": ?"commit"\}' "a headless /commit ran no skill"
