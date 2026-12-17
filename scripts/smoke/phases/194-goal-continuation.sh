#!/usr/bin/env bash
# Phase 194 — /goal continues through the model, rejects stale updates and resumes a paused goal

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Exercise the real tool loop (docs/slash-commands/goal.md). The first reply
# reports progress, leaving the next turn to inspect and complete the goal.
# Hold the next objective's first request until /goal pause has landed, then
# try to complete it from that stale reply. A fresh prompt checks its state
# before /goal resume. Each ordinary prompt also pins the position of the
# next request, catching an extra continuation without a timed absence check.
S194="${S}_goal"
WORK="$(work_dir goals)"
python3 - "$SMOKE_TMP" "$WORK" <<'PY' &
import itertools, json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

root = Path(sys.argv[1])
requests = itertools.count(1)
script = [
    "Checked the release notes.",
    "get_goal", "update_goal", "Audit confirmed.",
    "update_goal", "Left the handoff untouched.",
    "get_goal", "Reported the handoff status.",
    "get_goal", "update_goal", "Finished the handoff.",
    "Receipt recorded.",
    "create_goal", "Started the review.",
    "update_goal", "get_goal", "update_goal", "Rescan confirmed.",
    "update_goal", "Clear acknowledged.",
    "Final receipt.", "Only reviewed work.",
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
            self.send_error(400, "Unexpected continuation")
            return
        wait_for = {5: "paused", 15: "edited", 19: "cleared"}.get(n)
        if wait_for:
            deadline = time.monotonic() + 20
            while not (root / wait_for).exists():
                if time.monotonic() >= deadline:
                    self.send_error(400, f"Never received {wait_for}")
                    return
                time.sleep(0.05)
        step = script[n - 1]
        if step in ("get_goal", "create_goal", "update_goal"):
            args = {"get_goal": {}, "update_goal": {"status": "complete"},
                    "create_goal": {"objective": "Review version one", "token_budget": 1000}}[step]
            call = {"index": 0, "id": f"goal_{n}", "type": "function",
                    "function": {"name": step, "arguments": json.dumps(args)}}
            delta, reason = {"tool_calls": [call]}, "tool_calls"
        else:
            delta, reason = {"content": step}, "stop"
        frames = [{"choices": [{"delta": delta}]},
                  {"choices": [{"delta": {}, "finish_reason": reason}]}]
        if n == 1:
            (Path(sys.argv[2]) / "AGENTS.md").write_text("Read the new release policy.")
            # Only the uncached prompt and completion count toward the goal.
            frames.append({"choices": [], "usage": {"prompt_tokens": 120,
                           "prompt_tokens_details": {"cached_tokens": 100},
                           "completion_tokens": 7, "total_tokens": 127}})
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

# An automatic continuation has no UserPromptSubmit event. Hold one
# initial prompt in the hook until the terminal interrupts the turn.
cat >"$SMOKE_TMP/prompt.sh" <<'HANDLER'
root="$(dirname "$0")"
payload="$(cat)"
if [[ "$payload" == *"Await prompt review"* ]]; then
    echo "$payload" >"$root/review"
    exec sleep 30
fi
echo "$payload" >>"$root/prompts.jsonl"
HANDLER
cat >"$SMOKE_TMP/hooks.json" <<HOOKS
{"hooks":{"UserPromptSubmit":[{"hooks":[{"type":"command",
 "command":"bash $SMOKE_TMP/prompt.sh"}]}]}}
HOOKS
launch -n -c "$WORK" "$S194" 110 42 "env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PROJECT_DOC_MAX_BYTES=32768 ALTER_ZERO_HOOKS=1 ALTER_ZERO_HOOKS_FILE=$SMOKE_TMP/hooks.json ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in $BIN_ABS"
trust_hooks "$S194"

goal_reply() {
	local screen
	if ! screen="$(wait_summaries 15 "$S194" "$1" -S -200)"; then
		dump "waiting for $2" "$screen"
		fail "turn $1 never settled"
		exit 1
	fi
	dump "turn $1" "$(tail -20 <<<"$screen")"
	expect_has "$screen" -F "$2" "turn $1 did not reach '$2'"
}

submit "$S194" "/goal Audit the release"
goal_reply 2 "Audit confirmed."
history="$(pane "$S194" -S -200)"
[[ "$(grep -c '^● Goal set$' <<<"$history")" == 1 ]] ||
	fail "an automatic continuation must keep exactly one goal cell"
expect_has "$history" -E '^  ⎿  Audit the release$' "the original goal is missing"
keys "$S194" C-d Tab
classifier="$(wait_pane 5 "$S194" -F 'C L A S S I F I E R')" || fail "the classifier page never opened"
dump "classifier requests after the continuation" "$classifier"
expect_has "$classifier" -F "Audit the release" "the actual user prompt is missing"
expect_lacks "$classifier" -F "Continue working toward" "a synthetic goal prompt reached the permissions classifier"
keys "$S194" q
wait_for 5 "$S194" -F "Audit confirmed." || fail "the classifier page never closed"
submit "$S194" "/goal Verify the handoff"
wait_file 8 "$SMOKE_TMP/requests.jsonl" -F "Verify the handoff" ||
	fail "the new objective never reached the provider"
submit "$S194" "/goal pause"
paused="$(wait_pane 5 "$S194" -F 'Goal paused')" || fail "the goal did not pause mid-request"
dump "pause while the provider is still answering" "$paused"
touch "$SMOKE_TMP/paused"
goal_reply 3 "Left the handoff untouched."
submit "$S194" "Check the current status"
goal_reply 4 "Reported the handoff status."
submit "$S194" "/goal resume"
goal_reply 5 "Finished the handoff."
submit "$S194" "Leave a receipt"
goal_reply 6 "Receipt recorded."

# Model-created goals use the same editor and status. Delay the old
# completion until after a mid-turn edit, then read and finish the revision.
submit "$S194" "Set a goal to review version one"
goal_reply 7 "Started the review."
wait_file 8 "$SMOKE_TMP/requests.jsonl" -F 'Review version one' ||
	fail "the created goal never reached a continuation"
submit "$S194" "/goal edit"
wait_for 5 "$S194" -F '❯ Review version one' || fail "the editor lacks the created objective"
keys "$S194" C-u
submit "$S194" "Review version two"
wait_for 5 "$S194" -F 'Goal updated' || fail "the revised goal never landed"
touch "$SMOKE_TMP/edited"
goal_reply 8 "Rescan confirmed."

# A clear still wins over a completion already on its way. A final ordinary
# prompt proves that no extra goal turn got in first.
submit "$S194" "/goal Check withdrawal"
wait_file 8 "$SMOKE_TMP/requests.jsonl" -F 'Check withdrawal' ||
	fail "the last objective never reached the provider"
submit "$S194" "/goal clear"
wait_for 5 "$S194" -F 'Goal cleared' || fail "the goal did not clear mid-turn"
touch "$SMOKE_TMP/cleared"
goal_reply 9 "Clear acknowledged."
submit "$S194" "Leave the last receipt"
goal_reply 10 "Final receipt."
rollout="$(python3 -c 'import json, sys; print(json.loads(open(sys.argv[1]).readline())["transcript_path"])' "$SMOKE_TMP/prompts.jsonl")"
wait_file 5 "$rollout" -F '"type":"goal_cleared"' || fail "the cleared goal was never recorded"

# Interrupting before a prompt hook has allowed the objective returns a
# draft. A later ordinary turn cannot resume it or see it on replay.
submit "$S194" "/goal Await prompt review"
wait_file 8 "$SMOKE_TMP/review" -F "Await prompt review" || fail "the slow hook never started"
expect_file_lacks "$rollout" -F "Await prompt review" "an unreviewed objective became resumable on disk"
keys "$S194" Escape
wait_for 5 "$S194" -F '❯ /goal Await prompt review' || fail "Esc did not restore the unreviewed command"
keys "$S194" C-c
submit "$S194" '/goal resume'
wait_for 5 "$S194" -F 'No goal is set' || fail "an interrupted hook left a resumable goal"
submit "$S194" 'Only send reviewed work'
goal_reply 11 "Only reviewed work."
expect_file_lacks "$rollout" -F "Await prompt review" "the interrupted goal was saved"

if ! python3 - "$SMOKE_TMP" <<'PY'; then
import json, sys
from pathlib import Path

def records(path):
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]

def text(message):
    content = message.get("content")
    if isinstance(content, list):
        return "".join(part.get("text", "") for part in content)
    return content or ""

def result(messages, call_id):
    hits = [text(m) for m in messages if m.get("tool_call_id") == call_id]
    assert len(hits) == 1, (call_id, hits)
    return hits[0]

root = Path(sys.argv[1])
requests = records(root / "requests.jsonl")
hooks = records(root / "prompts.jsonl")
rollout = records(Path(hooks[0]["transcript_path"]))
prompts = ["Audit the release", "Verify the handoff", "Check the current status", "Leave a receipt",
           "Set a goal to review version one", "Check withdrawal", "Leave the last receipt",
           "Only send reviewed work"]
submitted = [p["prompt"] for p in hooks]
echoed = [r["payload"]["text"] for r in rollout
          if r["type"] == "message" and r["payload"]["role"] == "user"]
assert submitted == echoed == prompts, (submitted, echoed)
cells = [r["payload"] for r in rollout if r["type"] == "message"]
goals = [m["text"] for m in cells if m.get("goal")]
assert goals == [prompts[0], prompts[1], prompts[5]], goals
changes = [m["text"] for m in cells if m["role"] == "local"]
assert changes == ["Goal paused", "Goal resumed", "Goal updated\nReview version two", "Goal cleared"], changes
assert len(requests) == 22, f"expected 22 requests, got {len(requests)}"
assert "Await prompt review" not in json.dumps(requests), "the hook's pending objective reached the model"
messages = [r["messages"] for r in requests]
create = next(t["function"] for t in requests[0]["tools"] if t["function"]["name"] == "create_goal")
assert "get_goal" not in create["description"], create
# Only /goal submissions get a block. Hooks and the rollout kept the plain text.
for n, objective in zip((1, 5, 19), goals):
    opening = text(messages[n - 1][-1])
    block = ('<alter_zero_internal_context source="user_goal">\n'
             f'  User set the goal: {json.dumps(objective)}\n'
             '  User set goal status: "active".\n'
             '</alter_zero_internal_context>')
    assert opening.endswith(block) and opening.count(objective) == 1, opening
assert 'source="user_goal"' not in text(messages[12][-1]), messages[12][-1]
for message in messages[-1]:
    if message["role"] == "user":
        assert not any(label in text(message) for label in ["Goal set", *changes]), message
assert "Read the new release policy." in json.dumps(messages[1]), "project guidance was not refreshed"
for transcript in messages:
    for m in transcript:
        if m["role"] in ("system", "developer"):
            assert all(p not in text(m) for p in prompts), "a user prompt reached the system prefix"
for n, prompt in zip((1, 5, 7, 12, 13, 19, 21, 22), prompts):
    last = messages[n - 1][-1]
    assert last["role"] == "user" and prompt in text(last), (n, last)
for n, objective in [(2, prompts[0]), (9, prompts[1])]:
    last = messages[n - 1][-1]
    assert last["role"] == "user" and objective in text(last), (n, last)
    assert "get_goal" not in text(last) and "update_goal" in text(last), last
    offered = {tool["function"]["name"] for tool in requests[n - 1]["tools"]}
    assert {"get_goal", "create_goal", "update_goal"} <= offered, offered

# The tool result the very next request read must replay under the same
# call id even after a later objective replaces the old one.
calls = {t["id"]: t["function"] for m in messages[-1] for t in m.get("tool_calls", [])}
tools = {r["payload"]["call_id"]: r["payload"] for r in rollout if r["type"] == "tool"}
for n, status in [(2, "active"), (3, "complete"), (5, None),
                  (7, "paused"), (9, "active"), (10, "complete")]:
    key = f"goal_{n}"
    call = calls[key]
    get = n in (2, 7, 9)
    assert call["name"] == ("get_goal" if get else "update_goal"), call
    assert json.loads(call["arguments"]) == ({} if get else {"status": "complete"}), call
    output = result(messages[n], key)
    print(key, output)
    assert result(messages[-1], key) == output, f"{key} changed on replay"
    assert tools[key]["ok"] == (status is not None), tools[key]
    if status is not None:
        reply = json.loads(output)
        goal = reply["goal"]
        assert goal.get("threadId") == hooks[0]["session_id"], goal
        assert 0 < goal.get("createdAt", 0) <= goal.get("updatedAt", 0), goal
        assert reply["remainingTokens"] is None, reply
        assert goal["timeUsedSeconds"] >= 0, goal
        assert goal["status"] == status, goal
        assert goal["objective"] == prompts[0 if n < 5 else 1], goal
        if n == 2:
            assert goal["tokensUsed"] == 27, goal

for n, name, status, version in [
    (13, "create_goal", "active", "one"),
    (15, "update_goal", None, None),
    (16, "get_goal", "active", "two"),
    (17, "update_goal", "complete", "two"),
    (19, "update_goal", None, None),
]:
    key = f"goal_{n}"
    assert calls[key]["name"] == name
    output = result(messages[n], key)
    assert result(messages[-1], key) == output
    assert tools[key]["ok"] == (status is not None), tools[key]
    if status:
        response = json.loads(output)
        assert response["goal"]["status"] == status, response
        assert response["goal"]["threadId"] == hooks[0]["session_id"]
        if n == 13:
            created = response["goal"]["createdAt"]
        assert 0 < created == response["goal"]["createdAt"] <= response["goal"]["updatedAt"]
        assert response["goal"]["objective"] == f"Review version {version}", response
        assert response["remainingTokens"] == 1000, response
assert "Review version two" in text(messages[15][-1]), messages[15][-1]
# The hook rollback rewrites the rollout with only the current state.
assert not any(r["type"] == "goal" for r in rollout), "an old goal survived the rewrite"
PY
	fail "the user prompts, goal tool results or replay differed from the scripted conversation"
fi
