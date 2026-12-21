#!/usr/bin/env bash
# Phase 200 — sign in to Meta Muse and use the minted key for the catalog and a turn

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# Like Phase 174, but approval supplies an identity token, never the
# inference credential. Verify the exchange, reuse and rejection of the key.
S200="${S}_meta"
META_LOG="$SMOKE_TMP/meta.log"
META_PORT="$SMOKE_TMP/meta.port"
python3 - "$META_PORT" "$META_LOG" <<'PY' &
import json, sys
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs

client = "1031625952748946"
polls = keys = turns = 0

class Stub(BaseHTTPRequestHandler):
    def reply(self, status, data, mime="application/json"):
        payload = (data if isinstance(data, str) else json.dumps(data)).encode()
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def record(self):
        with open(sys.argv[2], "a") as log:
            print(self.path, self.headers.get("Authorization", "-"), file=log)

    def do_GET(self):
        self.record()
        if self.path == "/unsupported-browser":
            self.reply(200, "<html>Unsupported browser</html>", "text/html")
            return
        assert self.path == "/v1/models"
        assert self.headers["Authorization"] == "Bearer minted-1"
        self.reply(200, {"data": [{"id": "muse-image-2.0"}, {"id": "muse-spark-1.3"}]})

    def do_POST(self):
        global polls, keys, turns
        self.record()
        body = self.rfile.read(int(self.headers["Content-Length"])).decode()
        # An account Meta signs in but issues no key: the same flow under
        # /noplan, logged as such, with a refused mint.
        no_plan = self.path.startswith("/noplan/")
        if no_plan:
            self.path = self.path[len("/noplan"):]
        # auth.meta.com redirects unnamed clients to an HTML page. A form
        # submission must never follow that redirect and parse the page as JSON.
        if self.path.startswith("/redirect/") or (
            self.path.startswith("/oidc/") and not self.headers.get("User-Agent")
        ):
            self.send_response(302)
            self.send_header("Location", "/unsupported-browser")
            self.end_headers()
            return
        if self.path.startswith("/portal/"):
            self.reply(200, "<html>private portal body</html>", "text/html")
            return
        if self.path.startswith(("/oidc/", "/muse-code/")):
            assert self.headers.get("User-Agent", "").startswith("alter-zero/")
        if self.path.startswith("/oidc/"):
            assert self.headers["Content-Type"] == "application/x-www-form-urlencoded"
            assert self.headers.get("Authorization") is None
            form = parse_qs(body)
            assert form["client_id"] == [client]
            if self.path == "/oidc/device/authorization/":
                assert len(form) == 1
                self.reply(200, {"device_code": "secret+code", "user_code": "MUSE-TEST",
                    "verification_uri": base + "/device",
                    "verification_uri_complete": base + "/device?code=MUSE-TEST",
                    "interval": 1, "expires_in": 300})
            else:
                assert self.path == "/oidc/device/token/"
                assert form["grant_type"] == ["urn:ietf:params:oauth:grant-type:device_code"]
                assert form["device_code"] == ["secret+code"]
                polls += 1
                if polls == 1:
                    self.reply(400, {"error": "authorization_pending"})
                else:
                    self.reply(200, {"access_token": "identity-200"})
        elif self.path == "/muse-code/key":
            assert self.headers["Authorization"] == "Bearer identity-200"
            assert self.headers["x-api-version"] == "1.0.0"
            assert json.loads(body) == {}
            if no_plan:
                self.reply(403, {"title": "Forbidden", "detail": "Forbidden", "status": 403})
                return
            keys += 1
            self.reply(200, {"api_key": f"minted-{keys}"})
        else:
            assert self.path == "/v1/responses"
            request = json.loads(body)
            assert request["model"] == "muse-spark-1.3"
            assert request["reasoning"]["effort"] == "xhigh"
            assert request["max_output_tokens"] == 131072
            assert request["prompt_cache_key"]
            turns += 1
            if turns == 1:
                self.reply(401, {"error": {"code": "invalid_api_key"}})
            else:
                assert self.headers["Authorization"] == "Bearer minted-2"
                frames = [{"type": "response.output_text.delta", "delta": "Hello from Muse."},
                          {"type": "response.completed", "response": {"status": "completed",
                           "usage": {"input_tokens": 72, "output_tokens": 5}}}]
                self.reply(200, "".join("data: " + json.dumps(f) + "\n\n" for f in frames),
                           "text/event-stream")

    def log_message(self, *_args):
        pass

server = HTTPServer(("127.0.0.1", 0), Stub)
base = f"http://127.0.0.1:{server.server_port}"
with open(sys.argv[1], "w") as port:
    print(base, file=port)
server.serve_forever()
PY
META_SERVER=$!
smoke_on_exit kill "$META_SERVER"
for _ in {1..50}; do
	[ -s "$META_PORT" ] && break
	sleep 0.1
done
META_BASE="$(cat "$META_PORT")" || fail "Meta stub did not start"
cat >"$SMOKE_CFG/providers.toml" <<EOF
[providers.meta.kwargs]
api_base = "$META_BASE/v1"

[providers.meta_muse.kwargs]
api_base = "$META_BASE/v1"
EOF

start_muse_login() {
	local session="$1" issuer="$2" subs
	launch -c "$(work_dir)" "$session" 110 34 "env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_META_ISSUER=$issuer $CFG_ENV_NOHIST ALTER_ZERO_STARTUP_DELAY_MS=$SMOKE_STARTUP_MS $BIN_ABS"
	submit "$session" /login
	wait_for 5 "$session" -F "Select login method" || fail "no login page"
	keys "$session" Enter
	subs="$(wait_pane 5 "$session" -F "Meta Muse")"
	dump "account sign-ins" "$subs"
	expect_has "$subs" -F "Meta Muse · ◯ unconfigured" "no Muse subscription"
	type_text "$session" "muse"
	wait_for 5 "$session" -F "❯ muse" || fail "no account filter"
	keys "$session" Enter
}

# A redirect or a proxy's HTML page must leave a usable error in the UI.
for failure in redirect portal; do
	session="${S}_$failure"
	start_muse_login "$session" "$META_BASE/$failure"
	page="$(wait_pane 5 "$session" -F "check access to auth.meta.com")"
	dump "Meta $failure" "$page"
	expect_has "$page" -F "check access to auth.meta.com" "no sign-in advice"
	expect_lacks "$page" -F "private portal body" "the sign-in page leaked a response"
	expect_lacks "$page" -F "line 1 column 1" "the sign-in page showed a JSON parse error"
done
expect_lacks "$(cat "$META_LOG")" -F "/unsupported-browser" "followed a device-code redirect"

# A key refused right after approval names the plan, never another
# sign-in, which would end the same way.
session="${S}_noplan"
start_muse_login "$session" "$META_BASE/noplan"
page="$(wait_pane 10 "$session" -F "refused to issue an API key")"
dump "Meta without a plan" "$page"
expect_has "$page" -F "(HTTP 403)" "the refusal did not keep Meta's status"
expect_has "$page" -F "subscription" "the refusal did not name the plan"
expect_lacks "$page" -F "sign in to Meta Muse again" "the refusal sent the user round the sign-in again"

start_muse_login "$S200" "$META_BASE"
device="$(wait_pane 5 "$S200" -F "MUSE-TEST")"
dump "Meta device code" "$device"
if [[ "$device" != *MUSE-TEST* ]]; then
	fail "no Meta code — check the authorization request's User-Agent"
	exit 1
fi
expect_has "$device" -F "$META_BASE/device?code=MUSE-TEST" "missing prefilled link"
expect_lacks "$device" -F "secret+code" "the private device code was displayed"
wait_for 10 "$S200" -F "Signed in to Meta Muse" || fail "Meta sign-in never succeeded"
expect_eq "$(cat "$SMOKE_CFG/.env")" "META_MUSE_IDENTITY_TOKEN=identity-200" "wrong stored credential"

submit "$S200" /model
picker="$(wait_pane 10 "$S200" -E "muse-spark-1\.3 +\[meta_muse\]")"
dump "Muse models" "$picker"
expect_has "$picker" -E "muse-spark-1\.3 +\[meta_muse\]" "Muse not listed"
expect_lacks "$picker" -F "muse-image" "image generator listed as a chat model"
keys "$S200" Enter
# A fresh pick starts at the level Meta runs with none sent: high for Spark.
wait_for 5 "$S200" -F "muse-spark-1.3 high" || fail "Spark did not start at Meta's default"
keys "$S200" C-t
wait_for 5 "$S200" -F "muse-spark-1.3 xhigh" || fail "Ctrl+T did not raise the effort"
submit "$S200" "$USER_MSG"
wait_for 10 "$S200" -F "send your message again" || fail "no rejected-key advice"
submit "$S200" "hello again"
reply="$(wait_pane 15 "$S200" -F "Hello from Muse.")"
dump "turn with a fresh key" "$reply"
expect_has "$reply" -F "Hello from Muse." "no reply on the replacement key"
expect_eq "$(grep -c '^/muse-code/key ' "$META_LOG")" "2" "expected one key at login and one after rejection"
expect_has "$(cat "$META_LOG")" -F "/v1/responses Bearer minted-1" "the first turn did not reuse the key"

submit "$S200" /usage
usage="$(wait_pane 5 "$S200" -F "Muse subscription limits")"
dump "Muse usage" "$usage"
expect_has "$usage" -F "Meta Muse" "the usage page did not name the subscription"
expect_has "$usage" -F "Muse subscription limits" "the usage page did not explain the missing meters"

# A pasted key and a Muse identity must be able to coexist.
keys "$S200" Escape
submit "$S200" /login
wait_for 5 "$S200" -F "Select login method" || fail "no second login page"
keys "$S200" Down Enter
wait_for 5 "$S200" -F "Meta · ◯ unconfigured" || fail "the subscription marked the API key configured"
type_text "$S200" "meta"
wait_for 5 "$S200" -F "❯ meta" || fail "no key filter"
keys "$S200" Enter
wait_for 5 "$S200" -F "Enter your Meta API key" || fail "no Meta key entry"
submit "$S200" "separate-test-key"
wait_for 5 "$S200" -F "Saved META_API_KEY" || fail "Meta API key was not saved"
saved="$(cat "$SMOKE_CFG/.env")"
expect_has "$saved" -F "META_API_KEY=separate-test-key" "wrong API key variable"
expect_has "$saved" -F "META_MUSE_IDENTITY_TOKEN=identity-200" "pasting a key replaced the Muse identity"
