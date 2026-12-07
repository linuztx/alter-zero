#!/usr/bin/env bash
# Phase 182 — a `fork` agent starts from the lead's conversation, on its model and tools

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# docs/agents/fork-agent.md, driven through the REAL backend against a stub
# provider, with the `fork` type the first launch seeds. A first turn says a
# codeword; the second asks the lead to fork, and the lead launches a
# foreground `fork` agent whose directive does not repeat it. The stub
# answers the fork with whatever codeword its request carries, so the answer
# coming back proves the copy. Then the requests themselves: the fork's opens
# with the lead's last request, message for message, on the same model and
# the same tools in the same order — the prefix the provider has cached —
# then the launching message, its call answered with the placeholder, the
# fork note in a <system-reminder>, and the directive.
S182="${S}_forkagent"
WORK="$(work_dir forkagent)"
STUB_LOG="$SMOKE_TMP/stub182.log"
STUB_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
python3 - "$STUB_PORT" "$STUB_LOG" <<'PY' &
import json, re, sys, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

port, log = int(sys.argv[1]), sys.argv[2]
lock = threading.Lock()

def text(message):
    content = message.get("content")
    if isinstance(content, list):
        return " ".join(part.get("text", "") for part in content if isinstance(part, dict))
    return content or ""

def said(words):
    return [{"choices": [{"delta": {"content": words}}]}]

def finish(reason):
    return [{"choices": [{"delta": {}, "finish_reason": reason}]}]

def calling(name, args, n):
    call = {"index": 0, "id": "call_182_%d" % n, "type": "function",
            "function": {"name": name, "arguments": json.dumps(args)}}
    return [{"choices": [{"delta": {"tool_calls": [call]}}]}] + finish("tool_calls")

class Stub(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        body = b'{"object":"list","data":[{"id":"stub-model"}]}'
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)).decode())
        messages = body.get("messages", [])
        # A fork is offered the lead's tools, `agent` among them: what tells
        # it apart is the note it reads after the copied conversation.
        fork = any(m.get("role") == "user" and "You are a fork:" in text(m)
                   for m in messages)
        tools = [(t.get("function") or {}).get("name") for t in body.get("tools") or []]
        with lock, open(log, "a") as f:
            f.write(json.dumps({"fork": fork, "model": body.get("model"), "tools": tools,
                                "messages": messages}) + "\n")
        last, n = messages[-1], len(messages)
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.send_header("connection", "close")
        self.end_headers()
        if fork:
            # Whatever codeword the copy carries is the answer.
            words = re.findall(r"codeword is (\w+)", " ".join(text(m) for m in messages))
            self.out(said("The codeword was %s." % (words[0] if words else "nowhere")))
            self.out(finish("stop"))
        elif last.get("role") == "user" and "smoke182 remember" in text(last):
            self.out(said("Noted."))
            self.out(finish("stop"))
        elif last.get("role") == "user" and "smoke182 fork" in text(last):
            self.out(calling("agent", {"description": "Recall the codeword",
                                       "prompt": "Say which codeword the user gave.",
                                       "subagent_type": "fork",
                                       "run_in_background": False}, n))
        else:
            self.out(said("All done."))
            self.out(finish("stop"))
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def out(self, frames):
        for frame in frames:
            self.wfile.write(("data: %s\n\n" % json.dumps(frame)).encode())
        self.wfile.flush()

    def log_message(self, *_args):
        pass

ThreadingHTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
STUB_PID=$!
smoke_on_exit kill "$STUB_PID"
PROVIDERS="$SMOKE_TMP/providers182.toml"
cat >"$PROVIDERS" <<EOF
[providers.stub]
name = "Stub"

[providers.stub.kwargs]
api_base = "http://127.0.0.1:$STUB_PORT/v1"
EOF
# NO_PROXY keeps a developer's proxy off the loopback.
REAL_APP="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 $CFG_ENV_NOHIST ALTER_ZERO_PERMISSIONS=0 ALTER_ZERO_PROVIDERS_FILE=$PROVIDERS ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model STUB_API_KEY=stand-in $BIN_ABS"
launch -c "$WORK" "$S182" 120 40 "$REAL_APP"

submit "$S182" "smoke182 remember: the codeword is PLUM"
wait_settled 30 "$S182" -S -100 -- -F "Noted." >/dev/null ||
	fail "the first turn never ended"
submit "$S182" "smoke182 fork"
main="$(wait_settled 60 "$S182" -S -300 -- -F "All done.")" ||
	fail "the turn that forked never ended"
dump "the lead's transcript" "$main"
# Matched without its bullet: a running cell's `●` blinks (docs/rendering/tool-pulse.md).
expect_has "$main" -F "Agent(Recall the codeword)" "the fork's agent cell is missing"

python3 - "$STUB_LOG" <<'PY' || fail "the fork's request is not the lead's conversation (see above)"
import json, sys

requests = [json.loads(line) for line in open(sys.argv[1]) if line.strip()]

def text(message):
    content = message.get("content")
    if isinstance(content, list):
        return " ".join(part.get("text", "") for part in content if isinstance(part, dict))
    return content or ""

def fail(why):
    print("FAIL: " + why)
    sys.exit(1)

forks = [r for r in requests if r["fork"]]
leads = [r for r in requests if not r["fork"]]
if len(forks) != 1:
    fail("expected one fork request, got %d" % len(forks))
fork = forks[0]
# The lead's request that launched it: the one whose answer was the call.
launching = [r for r in leads if "smoke182 fork" in text(r["messages"][-1])]
if not launching:
    fail("no lead request asked for the fork")
lead = launching[0]
print("lead request: %d messages, fork request: %d" % (len(lead["messages"]), len(fork["messages"])))
if fork["model"] != lead["model"]:
    fail("the fork ran on %r, the lead on %r" % (fork["model"], lead["model"]))
if fork["tools"] != lead["tools"]:
    fail("the fork was offered %r, the lead %r" % (fork["tools"], lead["tools"]))
head = fork["messages"][:len(lead["messages"])]
if head != lead["messages"]:
    fail("the fork's request does not open with the lead's")
rest = fork["messages"][len(lead["messages"]):]
roles = [m.get("role") for m in rest]
if roles != ["assistant", "tool", "user", "user"]:
    fail("after the copy: %r" % roles)
call = rest[0]["tool_calls"][0]
if call["function"]["name"] != "agent" or rest[1].get("tool_call_id") != call["id"]:
    fail("the launching call is not answered in the copy")
note = text(rest[2])
if not (note.startswith("<system-reminder>") and "You are a fork:" in note):
    fail("the fork note is missing: %r" % note[:120])
if text(rest[3]) != "Say which codeword the user gave.":
    fail("the fork's directive is %r" % text(rest[3]))
if "codeword is PLUM" not in " ".join(text(m) for m in head):
    fail("the first turn is not in the copy")
# The fork's answer is the lead's tool result.
answered = [text(m) for r in leads for m in r["messages"]
            if m.get("role") == "tool" and "The codeword was PLUM." in text(m)]
if not answered:
    fail("the fork's answer never reached the lead")
print("the fork answered: The codeword was PLUM.")
PY
tmux kill-session -t "$S182" 2>/dev/null
note "a fork agent starts from the lead's conversation, on its model and tools, and its answer comes back"
smoke_finish
