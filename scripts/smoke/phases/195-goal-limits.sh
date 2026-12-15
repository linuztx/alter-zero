#!/usr/bin/env bash
# Phase 195 — queued input takes priority over a goal and a spent budget stops work

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# docs/slash-commands/goal.md. The provider holds the first turn open so
# Tab can enqueue a follow-up. The follow-up spends the last tokens in a
# goal, then the provider pauses and reports its final usage.
S195="${S}_limits"
WORK="$(work_dir goals)"
python3 - "$SMOKE_TMP" <<'PY' &
import itertools, json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

root = Path(sys.argv[1])
requests = itertools.count(1)
script = [
    ("create_goal", {"objective": "Review changes", "token_budget": 50}),
    "Started reviewing.",
    ("get_goal", {}), ("update_goal", {"status": "paused"}), "Stopped at the budget.",
    "Cannot reach the service.", "Cannot reach the service.", "Cannot reach the service.",
    ("update_goal", {"status": "complete"}), "Verified the service.",
    "Receipt saved.",
    ("create_goal", {"objective": "Review the receipt", "token_budget": 25}),
    ("update_goal", {"status": "complete"}), "Verified on budget.",
]

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        self.reply(b'{"data":[{"id":"stub-model"}]}', "application/json")

    def do_POST(self):
        n = next(requests)
        body = self.rfile.read(int(self.headers["content-length"]))
        (root / f"{n}.json").write_bytes(body)
        if n > len(script):
            self.send_error(400, "Unexpected continuation")
            return
        if n == 2:
            deadline = time.monotonic() + 20
            while not (root / "queued").exists():
                if time.monotonic() >= deadline:
                    self.send_error(400, "No follow-up queued")
                    return
                time.sleep(0.05)
        step = script[n - 1]
        if isinstance(step, tuple):
            name, args = step
            call = {"index": 0, "id": f"limit_{n}", "type": "function",
                    "function": {"name": name, "arguments": json.dumps(args)}}
            delta, reason = {"tool_calls": [call]}, "tool_calls"
        else:
            delta, reason = {"content": step}, "stop"
        frames = [{"choices": [{"delta": delta}]},
                  {"choices": [{"delta": {}, "finish_reason": reason}]}]
        if n == 3:
            frames.append({"choices": [], "usage": {"prompt_tokens": 57,
                           "prompt_tokens_details": {"cached_tokens": 10},
                           "completion_tokens": 6, "total_tokens": 63}})
        if n == 4:
            frames.append({"choices": [], "usage": {"prompt_tokens": 8,
                           "completion_tokens": 2, "total_tokens": 10}})
        if n == 13:
            frames.append({"choices": [], "usage": {"prompt_tokens": 20,
                           "completion_tokens": 5, "total_tokens": 25}})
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
PROVIDER="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PROVIDERS_FILE=$SMOKE_TMP/providers.toml ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in"
launch -c "$WORK" "$S195" 105 38 "$PROVIDER $BIN_ABS"
submit "$S195" "Create a goal to review changes with a budget of 50 tokens"
wait_file 8 "$SMOKE_TMP/2.json" -F "Review changes" || fail "the provider never created the goal"
type_text "$S195" "Read the checklist first"
keys "$S195" Tab
wait_for 5 "$S195" -F '  ❯ Read the checklist first' || fail "Tab did not queue the follow-up"
touch "$SMOKE_TMP/queued"
budget="$(wait_pane 10 "$S195" -F 'Stopped at the budget.')" || fail "the queued turn did not settle"
dump "goal budget" "$budget"
expect_has "$budget" -F 'Goal unmet (63 / 50 tokens)' "the billed tokens or status are wrong"
submit "$S195" "/goal edit"
wait_for 5 "$S195" -F '❯ Review changes' || fail "the limited goal was not editable"
submit "$S195" " again"
wait_for 5 "$S195" -F 'Goal updated' || fail "the edit never landed"
submit "$S195" "/goal resume"
wait_for 5 "$S195" -F 'Goal token budget spent' || fail "resume overrode the spent budget"
submit "$S195" "/goal clear"
wait_for 5 "$S195" -F 'Goal cleared' || fail "the spent goal did not clear"

# A tool-free reply that repeats without progress stalls. The same
# conversation can then be resumed and finished after the blocker clears.
submit "$S195" "/goal Verify a service"
stalled="$(wait_pane 12 "$S195" -F 'Goal stalled (/goal resume)')" || fail "three identical replies never stalled"
dump "stalled" "$stalled"
submit "$S195" "/goal resume"
wait_for 8 "$S195" -F 'Verified the service.' || fail "the goal never resumed after the stall"
submit "$S195" "Leave a receipt"
wait_for 8 "$S195" -F 'Receipt saved.' || fail "an extra continuation displaced the receipt"

# The completion call and the usage that reaches the limit arrive in the
# same reply. The wrap-up must see the completion without a stale warning.
submit "$S195" "Create a goal to review the receipt with a budget of 25 tokens"
wait_for 8 "$S195" -F 'Verified on budget.' || fail "the final goal did not finish"
wait_for 5 "$S195" -F 'Goal achieved (25 tokens)' || fail "the last round could not complete the goal"

if ! python3 - "$SMOKE_TMP" <<'PY'; then
import json, sys
from pathlib import Path
root = Path(sys.argv[1])
def messages(n):
    return json.loads((root / f"{n}.json").read_bytes())["messages"]
assert "Read the checklist first" in json.dumps(messages(3)[-1]), "the goal overtook queued input"
goal = next(m for m in messages(4) if m.get("tool_call_id") == "limit_3")
state = json.loads(goal["content"])
assert state["remainingTokens"] == 0 and state["goal"]["status"] == "budgetLimited", state
assert "token budget" in json.dumps(messages(4)[-1]), "the budget warning never reached the next round"
wrap = next(m for m in messages(5) if m.get("tool_call_id") == "limit_4")
final = json.loads(wrap["content"])["goal"]
assert final["tokensUsed"] == 63 and final["status"] == "budgetLimited", final
assert "Verify a service" in json.dumps(messages(6)[-1]), "a spent goal restarted"
assert "Leave a receipt" in json.dumps(messages(11)[-1]), "a finished goal restarted"
done = messages(14)[-1]
assert done.get("tool_call_id") == "limit_13", done
assert json.loads(done["content"])["goal"]["status"] == "complete", done
PY
	fail "the provider saw the wrong goal or turn order"
fi

# No tools means the model cannot report completion. Preserve the draft.
S195T="${S}_tools_off"
launch -c "$WORK" "$S195T" 105 28 "$PROVIDER ALTER_ZERO_TOOLS=0 $BIN_ABS"
submit "$S195T" "/goal Check the docs"
refused="$(wait_pane 5 "$S195T" -F 'Turn on Tools in /settings')" || fail "Tools off did not explain how to start work"
expect_has "$refused" -F '❯ /goal Check the docs' "the refused objective disappeared"
