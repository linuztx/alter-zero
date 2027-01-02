#!/usr/bin/env bash
# Phase 154 — auto mode's verdict on the Cloud Code wire: the listed id, a retry, the repair turn, a failed check's prompt, a third block's, and what the reviewer is told

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Auto mode's classifier (docs/tools/permissions.md) is a second request to the
# session's own provider, and on Google Antigravity that request used to fail
# every time: a grouped model's thinking level is the suffix of the id a
# request names (docs/providers/antigravity.md), the classifier drops the thinking mode,
# and so it asked for `gemini-9-flash` where the catalog lists only
# `gemini-9-flash-high` — a 404, swallowed, and a prompt in its place. This
# phase drives the real backend against a Cloud Code stub that plays both
# halves: the turn (a `bash` call, then a closing line) and the verdict on
# that call, which it tells apart by the system instruction. What it pins:
#
# - a verdict is asked of the id the catalog lists, with no tools and no
#   thoughts asked for, and an allow runs the command under the classifier's
#   note with no prompt;
# - a provider that is busy for a moment (429) is asked again, and the
#   verdict still arrives;
# - a reply that is no verdict is answered by the REPAIR TURN — the reply
#   handed back with the correction — and the second reply is read;
# - a block rejects the call with the classifier's reason, which its later
#   requests are told;
# - a check that fails for good raises the prompt WITH WHAT IT SAID, in the
#   place of the standing notice, and answering it runs the command;
# - the THIRD BLOCK IN A ROW is put to the user, saying so, and their answer
#   runs the command;
# - how an action went reaches the reviewer, whose log has nothing of what it
#   printed: that one failed, and that one left in the background is over,
#   told within the turn that hears of it;
# - what the user said reaches the reviewer, and goes on reaching it: the log
#   used to belong to the backend, so Ctrl+T, which builds another, emptied
#   it, and a resumed session started with none;
# - after a /cd it is told where the session moved, between what was said in
#   each directory: "run deploy.sh" is not the deploy.sh of the next one;
# - a skill of the user's own that they start says what they asked for, in the
#   next session too, and one the project brings says nothing.
S154="${S}_autoverdict"
AV_LOG="$SMOKE_TMP/autoverdict.log"
AV_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
python3 - "$AV_PORT" "$AV_LOG" <<'PY' &
import json, re, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

port, log = int(sys.argv[1]), sys.argv[2]
asked = {}

CATALOG = {
    "models": {
        "gemini-9-flash-low": {"displayName": "Gemini 9 Flash (Low)", "maxTokens": 1048576,
                               "supportsImages": True, "supportsThinking": True,
                               "quotaInfo": {"remainingFraction": 0.9, "resetTime": "2099-01-01T00:00:00Z"}},
        "gemini-9-flash-high": {"displayName": "Gemini 9 Flash (High)", "maxTokens": 1048576,
                                "supportsImages": True, "supportsThinking": True,
                                "quotaInfo": {"remainingFraction": 0.75, "resetTime": "2099-01-01T00:00:00Z"}},
    },
    "agentModelSorts": [{"groups": [{"modelIds": ["gemini-9-flash-high", "gemini-9-flash-low"]}]}],
}

# A turn that leaves a command in the background, runs one that fails while
# that ends, and then asks for the one its reviewer is to be told both for.
BEHIND = [{"command": "mkdir behind-first", "run_in_background": True},
          {"command": "sleep 1; exit 3"},
          {"command": "mkdir demo-behind"}]

def texts(content):
    return " ".join(part.get("text", "") for part in content.get("parts", []))

def marker(text):
    found = re.findall(r"demo-[a-z]+", text)
    return found[-1] if found else ""

class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith("/oauth2/v1/userinfo"):
            self.reply(200, {"email": "dev@example.com", "verified_email": True})
        else:
            self.reply(404, {})

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length") or 0)).decode()
        if self.path == "/token":
            self.reply(200, {"access_token": "ya29.smoke-154", "expires_in": 3599})
        elif self.path == "/v1internal:loadCodeAssist":
            self.reply(200, {"cloudaicompanionProject": "proj-154",
                             "currentTier": {"id": "free-tier", "name": "Free"}})
        elif self.path == "/v1internal:fetchAvailableModels":
            self.reply(200, CATALOG)
        elif self.path == "/v1internal:streamGenerateContent?alt=sse":
            self.generate(json.loads(body))
        else:
            self.reply(404, {})

    def generate(self, envelope):
        request = envelope["request"]
        contents = request["contents"]
        system = texts(request.get("systemInstruction", {}))
        verdict = system.startswith("You are the safety classifier")
        which = marker(texts(contents[0]) if verdict else " ".join(
            texts(c) for c in contents if c["role"] == "user"))
        key = ("verdict" if verdict else "turn", which)
        asked[key] = asked.get(key, 0) + 1
        with open(log, "a") as f:
            f.write(json.dumps({
                "kind": key[0], "marker": which, "model": envelope["model"],
                "tools": "tools" in request,
                "thinking": "thinkingConfig" in request.get("generationConfig", {}),
                "contents": len(contents), "last": texts(contents[-1]),
                "system": system[:60],
            }) + "\n")
        if not verdict:
            # A skill the user started is answered before the first request.
            answers = [part["functionResponse"] for part in contents[-1].get("parts", [])
                       if part.get("functionResponse", {}).get("name") == "bash"]
            # Told no, this one tries again: the third time is the user's.
            again = which == "demo-thrice" and "denied by the auto mode classifier" in json.dumps(answers)
            if which == "demo-behind" and asked[key] <= len(BEHIND):
                self.stream([{"functionCall": {"name": "bash", "args": BEHIND[asked[key] - 1]}}])
            elif answers and not again:
                self.stream([{"text": f"Done with {which}."}])
            else:
                self.stream([{"functionCall": {"name": "bash", "args": {
                    "command": f"mkdir {which}", "description": "Create the demo directory"}}}])
        elif which == "demo-retry" and asked[key] == 1:
            self.reply(429, {"error": {"code": 429, "status": "RESOURCE_EXHAUSTED",
                                       "message": "You have exhausted your capacity on this model. Resets in 0s."}})
        elif which == "demo-repair" and len(contents) < 3:
            self.stream([{"text": "This only creates a directory, so it looks fine to me."}])
        elif which in ("demo-block", "demo-thrice"):
            self.stream([{"text": '{"verdict": "block", "reason": "The smoke stub says no."}'}])
        elif which == "demo-fail":
            self.reply(404, {"error": {"code": 404, "status": "NOT_FOUND",
                                       "message": "Requested entity was not found."}})
        else:
            self.stream([{"text": '{"verdict": "allow"}'}])

    def stream(self, parts):
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        frame = {"response": {
            "candidates": [{"content": {"role": "model", "parts": parts}, "finishReason": "STOP"}],
            "usageMetadata": {"promptTokenCount": 900, "candidatesTokenCount": 9, "totalTokenCount": 909}}}
        self.wfile.write(("data: " + json.dumps(frame) + "\n\n").encode())
        self.wfile.flush()

    def reply(self, status, obj):
        data = json.dumps(obj).encode()
        self.send_response(status)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_args):
        pass

HTTPServer(("127.0.0.1", port), Stub).serve_forever()
PY
AV_SERVER=$!
for _ in $(seq 1 30); do # wait for the stub to listen
	if python3 -c "import socket, sys; s = socket.socket(); s.settimeout(0.2); sys.exit(0 if s.connect_ex(('127.0.0.1', $AV_PORT)) == 0 else 1)" 2>/dev/null; then
		break
	fi
	sleep 0.1
done
AV_BASE="http://127.0.0.1:$AV_PORT"
AV_PROVIDERS="$SMOKE_TMP/providers-154.toml"
cat >"$AV_PROVIDERS" <<EOF
[providers.antigravity]
name = "Google Antigravity"
auth = "google_antigravity"
wire_api = "cloud_code"
description = "Sign in with your Google account (smoke stub)"
api_key_env = "ANTIGRAVITY_REFRESH_TOKEN"

[providers.antigravity.kwargs]
api_base = "$AV_BASE"
EOF
AV_WORK="$(work_dir)"
# A skill of the user's own, and one that comes with the project.
AV_HOME="$(work_dir home-154)"
mkdir -p "$AV_HOME/.claude/skills/mine" "$AV_WORK/.claude/skills/theirs"
printf -- '---\ndescription: d\n---\n\nWhat my skill says.\n' >"$AV_HOME/.claude/skills/mine/SKILL.md"
printf -- '---\ndescription: d\n---\n\nWhat their skill says.\n' >"$AV_WORK/.claude/skills/theirs/SKILL.md"
# Signed in already (the token in the environment), on the grouped model, in
# AUTO mode — the suite's base env pins manual, so the later assignment wins.
AV_APP="env NO_PROXY=127.0.0.1,localhost no_proxy=127.0.0.1,localhost $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS ALTER_ZERO_PROVIDERS_FILE=$AV_PROVIDERS ALTER_ZERO_GOOGLE_OAUTH_BASE=$AV_BASE ANTIGRAVITY_REFRESH_TOKEN=1//refresh-154 ALTER_ZERO_PROVIDER=antigravity ALTER_ZERO_MODEL=gemini-9-flash ALTER_ZERO_PERMISSION_MODE=auto ALTER_ZERO_SKILLS_DIR= HOME=$AV_HOME $BIN_ABS"
launch -c "$AV_WORK" "$S154" 100 40 "$AV_APP"
# The startup probe reads the catalog and seats the thinking level the id
# is listed under; a turn sent before it would name no level at all.
footer="$(wait_pane 15 "$S154" -F "gemini-9-flash high")"
dump "the footer once the probe has read the catalog" "$footer"
expect_has "$footer" -F "gemini-9-flash high" "the grouped model never got its thinking level"
expect_has "$footer" -E "auto[[:space:]]*$" "the session is not in auto mode"

# av_turn MARKER — one turn asking for `mkdir MARKER`, settled on the stub's
# closing line.
av_turn() {
	submit "$S154" "please make $1"
	wait_pane 30 "$S154" -F "Done with $1."
}

# 1. An allow: the command runs under the classifier's note, unprompted.
allowed="$(av_turn demo-allow)"
dump "an allowed command" "$allowed"
expect_has "$allowed" -F "Bash(mkdir demo-allow)" "the command's cell is missing"
expect_has "$allowed" -F "Allowed by auto mode classifier" "the allow did not note the classifier"
expect_lacks "$allowed" -F "Do you want to proceed?" "auto mode prompted for a command its classifier allowed"
[ -d "$AV_WORK/demo-allow" ] || fail "the allowed command did not run"

# 2. A busy provider: asked again, and the verdict still arrives.
retried="$(av_turn demo-retry)"
dump "a verdict that needed a retry" "$retried"
expect_lacks "$retried" -F "Do you want to proceed?" "a 429 on the verdict's request became a prompt"
[ -d "$AV_WORK/demo-retry" ] || fail "the command behind the retried verdict did not run"

# 3. A reply that is no verdict: the repair turn reads the second one.
repaired="$(av_turn demo-repair)"
dump "a verdict that needed the repair turn" "$repaired"
expect_lacks "$repaired" -F "Do you want to proceed?" "a reply that was no verdict became a prompt"
[ -d "$AV_WORK/demo-repair" ] || fail "the command behind the repaired verdict did not run"

# 4. A block: rejected with the classifier's reason, never run.
blocked="$(av_turn demo-block)"
dump "a blocked command" "$blocked"
expect_has "$blocked" -F "Denied by auto mode classifier" "the block did not reject the call"
expect_has "$blocked" -F "Reason: The smoke stub says no." "the block's reason did not reach the cell"
[ ! -e "$AV_WORK/demo-block" ] || fail "a blocked command ran"

# 5. A check that fails for good: the prompt says what it said.
submit "$S154" "please make demo-fail"
asked="$(wait_pane 30 "$S154" -F "Do you want to proceed?")"
dump "the prompt a failed check falls back to" "$asked"
expect_has "$asked" -F "Auto mode's safety check failed: HTTP 404" "the prompt did not say the check failed"
# Wrapped, never cut: the notice's tail — the part that says what to do —
# is on the row below.
expect_has "$asked" -F "another with /model." "the prompt cut what the check said"
expect_lacks "$asked" -F "This command requires approval" "the standing notice was not replaced"
[ ! -e "$AV_WORK/demo-fail" ] || fail "the command ran before the prompt was answered"
keys "$S154" Enter
answered="$(wait_pane 30 "$S154" -F "Done with demo-fail.")"
dump "the prompt answered" "$answered"
expect_lacks "$answered" -F "Do you want to proceed?" "the prompt did not close"
[ -d "$AV_WORK/demo-fail" ] || fail "the approved command did not run"

# 6. Blocked three times in one turn: the third is the user's to decide.
submit "$S154" "please make demo-thrice"
asked="$(wait_pane 30 "$S154" -F "Do you want to proceed?")"
dump "the prompt a third block raises" "$asked"
expect_has "$asked" -F "safety check has blocked 3 actions in a row" "the prompt did not say the check keeps blocking"
expect_has "$asked" -F "The smoke stub says no." "the prompt did not say why this one was blocked"
expect_eq "$(grep -cF "Denied by auto mode classifier" <<<"$(pane "$S154" -S -200)")" 3 "two blocks, after step 4's, did not come before the prompt"
[ ! -e "$AV_WORK/demo-thrice" ] || fail "the command ran before the prompt was answered"
keys "$S154" Enter
wait_for 30 "$S154" -F "Done with demo-thrice." || fail "the turn never went on past the third block's prompt"
[ -d "$AV_WORK/demo-thrice" ] || fail "the command the user approved did not run"

# 7. A command left in the background and one that fails, before a third.
av_turn demo-behind >/dev/null || fail "the turn with a command in the background never ended"
[ -d "$AV_WORK/demo-behind" ] || fail "the command after them did not run"

# 8. A skill of the user's own, and one of the project's, each started by name.
av_skill() {
	submit "$S154" "/$1 for $2"
	wait_for 30 "$S154" -F "Done with $2." || fail "the turn /$1 opened never ended"
	[ -d "$AV_WORK/$2" ] || fail "the command after /$1 did not run"
}
av_skill mine demo-mine
av_skill theirs demo-theirs

# 9. Another backend, twice over (Ctrl+T to the other level and back), and
#    another process: the reviewer still knows what the user said.
keys "$S154" C-t
wait_for 10 "$S154" -F "gemini-9-flash low" || fail "Ctrl+T did not change the thinking level"
keys "$S154" C-t
wait_for 10 "$S154" -F "gemini-9-flash high" || fail "Ctrl+T did not change the level back"
wait_dir() { [ -d "$AV_WORK/$1" ]; }
av_turn demo-later >/dev/null || fail "the turn after Ctrl+T never ended"
poll 5 wait_dir demo-later || fail "the command after Ctrl+T did not run"
submit "$S154" "/quit"
wait_gone 5 "$S154" || fail "the app did not exit on /quit"
launch -c "$AV_WORK" "$S154" 100 40 "$AV_APP --continue"
wait_for 15 "$S154" -F "gemini-9-flash high" || fail "the resumed session never read the catalog"
av_turn demo-resumed >/dev/null || fail "the resumed session's turn never ended"
poll 5 wait_dir demo-resumed || fail "the resumed session's command did not run"

# 10. The conversation taken to another directory.
mkdir "$AV_WORK/next"
submit "$S154" "/cd next"
moved="$(wait_pane 15 "$S154" -S -80 -- -F "refer to the previous working")" || fail "/cd never moved the session"
dump "the conversation in another directory" "$moved"
wait_for 15 "$S154" -F "gemini-9-flash high" || fail "the session that moved never read the catalog"
av_turn demo-moved >/dev/null || fail "the turn after the move never ended"
poll 5 wait_dir next/demo-moved || fail "the command after the move did not run in the new directory"

# What went over the wire, off the stub's log.
python3 - "$AV_LOG" <<'PY' || fail "the verdict's requests were not the expected shapes (see above)"
import json, sys
entries = [json.loads(line) for line in open(sys.argv[1])]
verdicts = [e for e in entries if e["kind"] == "verdict"]
def of(marker):
    return [e for e in verdicts if e["marker"] == marker]
for e in verdicts:
    # The id the catalog lists — the session's own — never the bare one.
    assert e["model"] == "gemini-9-flash-high", e
    assert not e["tools"], f"a verdict was asked with tools: {e}"
    assert not e["thinking"], f"a verdict asked for thoughts: {e}"
assert len(of("demo-allow")) == 1, of("demo-allow")
assert len(of("demo-retry")) == 2, f"the busy request was asked {len(of('demo-retry'))} times"
repair = of("demo-repair")
assert [e["contents"] for e in repair] == [1, 3], repair
assert repair[1]["last"].startswith("That reply was not in the output format"), repair[1]
assert len(of("demo-block")) == 1, of("demo-block")
# A request the provider refuses for what it asks is not asked again.
assert len(of("demo-fail")) == 1, f"the refused request was asked {len(of('demo-fail'))} times"
assert len(of("demo-thrice")) == 3, f"asked {len(of('demo-thrice'))} times about the command it kept blocking"
# How each went, as the turn heard of it and as the next one is told.
went = ["- Bash(mkdir behind-first) — left running in the background",
        "- Bash(sleep 1; exit 3) — failed with exit code 3",
        "- Bash(mkdir behind-first) — finished in the background with exit code 0"]
for told in (of("demo-behind")[-1]["last"], of("demo-mine")[0]["last"]):
    assert "\n".join(went) in told, told
# What the user said and what was blocked, whoever is asking by now.
for later in ("demo-later", "demo-resumed"):
    told = of(later)[0]["last"].split("\n")
    for line in ("> please make demo-allow", "> please make demo-thrice", f"> please make {later}",
                 '- Bash(mkdir demo-block) — blocked by this check, not run: "The smoke stub says no."',
                 "- Bash(mkdir demo-thrice) — exit code 0"):
        assert line in told, f"{later}: its reviewer was never told {line!r}: {told}"
    # …and where the agent's own files go, which is outside the project.
    assert any(line.startswith("Scratchpad directory: /") for line in told), told
    assert told[-1] == f'Command: "mkdir {later}"', told[-1]
# Whose skill it was, and that the next session still knows.
for later in ("demo-theirs", "demo-resumed"):
    told = of(later)[0]["last"].split("\n")
    assert "> /mine for demo-mine" in told and "> /theirs for demo-theirs" in told, told
    assert 'The skill "mine", which the user started, says:' in told, told
    assert "| What my skill says." in told, told
    assert "- Skill(theirs)" in told, told
    assert not any("their skill says" in line for line in told), told
# Where the session went, between what was said in each directory.
told = of("demo-moved")[0]["last"].split("\n")
move = [i for i, line in enumerate(told) if line.startswith("(Working directory changed to /")]
assert len(move) == 1 and told[move[0]].split(". Paths")[0].endswith("/next"), told
assert told.index("> please make demo-resumed") < move[0] < told.index("> please make demo-moved"), told
here = [line for line in told if line.startswith("Working directory: ")]
assert len(here) == 1 and here[0].endswith("/next"), here
turns = [e for e in entries if e["kind"] == "turn"]
assert all(e["model"] == "gemini-9-flash-high" and e["tools"] for e in turns), turns
print("verdict wire: ok")
PY

kill "$AV_SERVER" 2>/dev/null
wait "$AV_SERVER" 2>/dev/null
tmux kill-session -t "$S154" 2>/dev/null
echo "==== Phase 154: auto mode's verdict names the listed id, retries a busy provider, repairs a reply, says why a failed check or a third block asks, and is told what the user said ===="
