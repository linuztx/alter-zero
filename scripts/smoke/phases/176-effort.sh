#!/usr/bin/env bash
# Phase 176 — /effort: the thinking slider, the provider's own level descriptions, and an older config.json learning them once

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# `/effort` lays the active model's thinking levels out as a slider
# (docs/slash-commands/effort.md): ←/→ move the knob, `d` takes it back to the default,
# Enter confirms, Esc cancels, and under
# the track sits what the knob's level is for — the provider's own words
# where its record gives them. Two halves. The offline dummy has no thinking,
# so the command must answer with Ctrl+T's toast and open nothing. Then a
# ChatGPT Codex model whose listing describes every level, served by a local
# stub standing in for the token mint and the `/models` catalog — started
# from a config.json written BEFORE descriptions were kept: a thinking blob
# with a chosen mode and no `descriptions` key. That launch must probe the
# listing ONCE, keep the chosen mode (the probe used to answer with the
# ladder's default), and write the record's descriptions and its default back
# to the file; the page must then show the stub's own sentences, mark the
# record's default, move with the keys, confirm into the footer and the file,
# and cancel without changing either; Ctrl+T, which cycles the same state,
# must end in the same toast — and a second launch, the descriptions now on
# file, must not ask the listing again.

# ---- half one: a model with no thinking has no slider ----
S176="${S}_noeffort"
launch "$S176" 80 24
type_text "$S176" "/effort"
palette="$(wait_pane 5 "$S176" -E "${PALETTE_ROW}effort +Choose the thinking effort")"
dump "the palette on /effort" "$palette"
expect_has "$palette" -E "${PALETTE_ROW}effort +Choose the thinking effort" "/effort is not a palette row"
keys "$S176" Enter
none="$(wait_pane 5 "$S176" -F "dummy_model_name does not support thinking")"
dump "/effort on the dummy" "$none"
expect_has "$none" -F "dummy_model_name does not support thinking" "/effort on a model with no thinking did not explain"
expect_lacks "$none" -F "Thinking effort" "/effort opened a slider on a model with no thinking"
expect_lacks "$none" -F "❯ /effort" "/effort was left in the composer or sent as a message"
expect_has "$none" -E "$FOOTER_RE" "the composer and its footer are gone"
tmux kill-session -t "$S176" 2>/dev/null

# ---- half two: a listing that describes its levels ----
S176B="${S}_effort"
E_LOG="$SMOKE_TMP/effort.log"
E_PORT="$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')"
python3 - "$E_PORT" "$E_LOG" <<'PY' &
import base64, json, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

port, log = int(sys.argv[1]), sys.argv[2]

def b64url(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()

# An access token whose claims name the seat; the app never verifies the
# signature (docs/providers/chatgpt.md), only reads the payload.
claims = {
    "https://api.openai.com/auth": {"chatgpt_account_id": "acct-176", "chatgpt_plan_type": "pro"},
    "exp": 4102444800,
}
jwt = ".".join([b64url(b'{"alg":"none"}'), b64url(json.dumps(claims).encode()), b64url(b"sig")])

# The catalog: one model, in the record's own shape — every level an
# `{effort, description}` entry, and the model's default named beside them
# (docs/slash-commands/effort.md). The sentences are this stub's own, so a page that shows
# them can only have read them here.
catalog = {"models": [{
    "slug": "gpt-5.6-sol",
    "display_name": "GPT-5.6 Sol",
    "context_window": 272000,
    "input_modalities": ["text", "image"],
    "default_reasoning_level": "medium",
    "supported_reasoning_levels": [
        {"effort": "low", "description": "Stub says: quick replies, light reasoning"},
        {"effort": "medium", "description": "Stub says: a balance for everyday tasks"},
        {"effort": "high", "description": "Stub says: greater depth for complex problems"},
        {"effort": "xhigh", "description": "Stub says: the deepest reasoning on offer"},
    ],
}]}

class Stub(BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length") or 0)).decode()
        with open(log, "a") as f:
            f.write(f"POST {self.path}\n")
        if self.path == "/oauth/token":
            self.reply(200, {"access_token": jwt, "refresh_token": "rt-176"})
        else:
            self.reply(404, {})

    def do_GET(self):
        with open(log, "a") as f:
            f.write(f"GET {self.path}\n")
        if self.path.startswith("/models"):
            self.reply(200, catalog)
        else:
            self.reply(404, {})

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
E_SERVER=$!
smoke_on_exit kill "$E_SERVER"
for _ in $(seq 1 30); do # wait for the stub to listen
	if python3 -c "import socket, sys; s = socket.socket(); s.settimeout(0.2); sys.exit(0 if s.connect_ex(('127.0.0.1', $E_PORT)) == 0 else 1)" 2>/dev/null; then
		break
	fi
	sleep 0.1
done
E_BASE="http://127.0.0.1:$E_PORT"
E_PROVIDERS="$SMOKE_TMP/providers.toml"
cat >"$E_PROVIDERS" <<TOML
[providers.chatgpt_codex]
name = "ChatGPT Codex"
auth = "chatgpt_codex"
wire_api = "responses"
description = "Sign in with your ChatGPT Plus/Pro account"
api_key_env = "CHATGPT_CODEX_REFRESH_TOKEN"

[providers.chatgpt_codex.kwargs]
api_base = "$E_BASE"
TOML
# The settings an older build left behind: the model picked, `high` chosen
# with Ctrl+T, everything else about the model known — and no `descriptions`
# key in the thinking blob, since nothing kept them then. Its ladder is a
# level short of the stub's, as a file that old may well be.
E_SETTINGS="$SMOKE_CFG/config.json"
cat >"$E_SETTINGS" <<'JSON'
{
  "provider": "chatgpt_codex",
  "model": "gpt-5.6-sol",
  "thinking": {"supported": true, "mode": "high", "efforts": ["low", "medium", "high"], "can_disable": true},
  "vision": true,
  "context": 272000,
  "speed": {}
}
JSON
E_DIR="$(work_dir)"
E_APP="env NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 ALTER_ZERO_OPENAI_ISSUER=$E_BASE ALTER_ZERO_PROVIDERS_FILE=$E_PROVIDERS CHATGPT_CODEX_REFRESH_TOKEN=rt-176 $APP_ABS"
launch -c "$E_DIR" "$S176B" 100 30 "$E_APP"

# The file's own mode leads the session from the first frame…
seeded="$(wait_pane 8 "$S176B" -E "$(footer_model_re 'gpt-5\.6-sol high \(chatgpt-codex\)')")"
dump "the launch on the older file" "$seeded"
expect_has "$seeded" -E "$(footer_model_re 'gpt-5\.6-sol high \(chatgpt-codex\)')" "the saved mode did not seed the footer"
# …and the probe that file is owed writes the record's descriptions and its
# default back, under the mode that was chosen.
if ! poll 10 grep -q "Stub says: greater depth" "$E_SETTINGS"; then
	fail "the launch never wrote the record's level descriptions to config.json"
fi
learned="$(cat "$E_SETTINGS" 2>/dev/null)"
dump "config.json after the probe" "$learned"
expect_has "$learned" -F '"high": "Stub says: greater depth for complex problems"' "the description is not kept under its level"
expect_has "$learned" -F '"default_effort": "medium"' "the record's default was not kept"
expect_has "$learned" -F '"xhigh"' "the fresh ladder did not replace the file's"
expect_has "$learned" -F '"mode": "high"' "the probe did not keep the chosen mode"
expect_lacks "$learned" -F '"mode": "medium"' "the probe reset the chosen mode to the default"
kept="$(pane "$S176B")"
expect_has "$kept" -E "$(footer_model_re 'gpt-5\.6-sol high \(chatgpt-codex\)')" "the footer lost the chosen mode to the probe"

# The page: the whole ladder on one track, the knob on the session's level,
# that level checked, the record's default tagged, and under it the record's
# own sentence for the knob's level.
type_text "$S176B" "/effort"
sleep 0.3
keys "$S176B" Enter
page="$(wait_pane 8 "$S176B" -F "Thinking effort")"
dump "the /effort page" "$page"
expect_has "$page" -F "How much gpt-5.6-sol thinks before it answers" "the subtitle does not name the model"
expect_has "$page" -E "^  faster +deeper$" "the axis is missing"
expect_has "$page" -E "^  ●(━)+●(━)+●(━)+◉(─)+○$" "the track is not filled up to the knob on high"
expect_has "$page" -E "^  off +low +medium +high ✓ +xhigh$" "the levels are not named under the track, the current one checked"
expect_has "$page" -E "^ +default$" "the default stop is not tagged"
expect_has "$page" -E "^  High · current$" "the caption does not name the knob's level"
expect_has "$page" -F "  Stub says: greater depth for complex problems" "the page does not show the record's own description"
expect_has "$page" -F "←/→ to adjust · d for default · Enter to confirm · Esc to cancel" "the hint is missing"
expect_lacks "$page" -E "^❯" "the composer is still on screen under the page"
# The `default` tag stands under `medium`: the record's own default.
default_col="$(printf '%s\n' "$page" | grep -E '^ +default$' | head -1 | awk '{ print index($0, "default") }')"
medium_col="$(printf '%s\n' "$page" | grep -E '^  off +low +medium' | head -1 | awk '{ print index($0, "medium") }')"
if [ -z "$default_col" ] || [ -z "$medium_col" ] || [ "$((default_col - medium_col))" -lt -1 ] || [ "$((default_col - medium_col))" -gt 1 ]; then
	fail "the default tag (column ${default_col:-none}) is not under medium (column ${medium_col:-none})"
fi

# ← moves the knob one level: the track gives a stop back and the caption
# and the description follow — nothing is applied yet.
keys "$S176B" Left
left="$(wait_pane 5 "$S176B" -E "^  Medium · default$")"
dump "after ←" "$left"
expect_has "$left" -E "^  ●(━)+●(━)+◉(─)+○(─)+○$" "← did not move the knob to medium"
expect_has "$left" -F "  Stub says: a balance for everyday tasks" "the description did not follow the knob"
# Home is the lowest stop — `off`, which the record does not describe, so
# the built-in line stands in — and End the highest.
keys "$S176B" Home
home="$(wait_pane 5 "$S176B" -E "^  Off$")"
dump "after Home" "$home"
expect_has "$home" -E "^  ◉(─)+○(─)+○(─)+○(─)+○$" "Home did not move the knob to the lowest stop"
expect_has "$home" -F "  No thinking before the answer" "an undescribed level does not read the built-in line"
keys "$S176B" End
end="$(wait_pane 5 "$S176B" -E "^  Extra high$")"
dump "after End" "$end"
expect_has "$end" -E "^  ●(━)+●(━)+●(━)+●(━)+◉$" "End did not move the knob to the highest stop"
expect_has "$end" -F "  Stub says: the deepest reasoning on offer" "the top level's description is missing"
# → at the top stays at the top: a slider does not wrap.
keys "$S176B" Right
sleep 0.4
top="$(pane "$S176B")"
expect_has "$top" -E "^  Extra high$" "→ past the last stop moved the knob"

# `d` takes the knob back to the default — medium, the record's own — from
# wherever it was moved to. Then Enter confirms: the page closes, the toast
# names the level and repeats the record's own line for it, the footer wears
# it, and the file records it.
keys "$S176B" d
wait_for 5 "$S176B" -E "^  Medium · default$" || fail "d did not take the knob back to the default"
keys "$S176B" Enter
confirmed="$(wait_pane 8 "$S176B" -F "Thinking: medium")"
dump "after Enter" "$confirmed"
expect_has "$confirmed" -F "Thinking: medium — Stub says: a balance for everyday tasks" "the confirm's toast does not repeat the record's description"
expect_has "$confirmed" -E "$(footer_model_re 'gpt-5\.6-sol medium \(chatgpt-codex\)')" "the footer does not wear the confirmed level"
expect_lacks "$confirmed" -F "Thinking effort" "the page stayed open after the confirm"
expect_has "$confirmed" -E "^❯" "the composer did not come back"
if ! poll 5 grep -q '"mode": "medium"' "$E_SETTINGS"; then
	fail "the confirmed level was not written to config.json"
fi

# Reopened, the check has moved with the session — and Esc after moving the
# knob changes nothing.
type_text "$S176B" "/effort"
sleep 0.3
keys "$S176B" Enter
reopened="$(wait_pane 8 "$S176B" -E "^  Medium · current · default$")"
dump "the page reopened" "$reopened"
expect_has "$reopened" -E "^  off +low +medium ✓ +high +xhigh$" "the check did not move to the confirmed level"
keys "$S176B" Right
wait_for 5 "$S176B" -E "^  High$" || fail "the knob did not move on the reopened page"
keys "$S176B" Escape
cancelled="$(wait_pane 5 "$S176B" -E "^❯")"
dump "after Esc" "$cancelled"
expect_lacks "$cancelled" -F "Thinking effort" "Esc did not close the page"
expect_has "$cancelled" -E "$(footer_model_re 'gpt-5\.6-sol medium \(chatgpt-codex\)')" "Esc changed the session's level"
expect_lacks "$cancelled" -F "Thinking: high" "Esc confirmed the level the knob was on"
expect_file_has "$E_SETTINGS" -F '"mode": "medium"' "Esc wrote a level to config.json"

# Ctrl+T cycles the same state one step — medium to high — and ends in the
# same toast, the record's line included.
keys "$S176B" C-t
cycled="$(wait_pane 8 "$S176B" -F "Thinking: high")"
dump "after Ctrl+T" "$cycled"
expect_has "$cycled" -F "Thinking: high — Stub says: greater depth for complex problems" "Ctrl+T's toast does not repeat the record's description"
expect_has "$cycled" -E "$(footer_model_re 'gpt-5\.6-sol high \(chatgpt-codex\)')" "Ctrl+T did not move the footer's level"
if ! poll 5 grep -q '"mode": "high"' "$E_SETTINGS"; then
	fail "the cycled level was not written to config.json"
fi

# One listing fetch so far: the probe the older file was owed.
e_lists="$(grep -c '^GET /models' "$E_LOG" 2>/dev/null || true)"
expect_eq "${e_lists:-0}" 1 "the listing was fetched other than once on the first launch"
tmux kill-session -t "$S176B" 2>/dev/null

# ---- a second launch asks nothing: the descriptions are on file ----
S176C="${S}_effort2"
launch -c "$E_DIR" "$S176C" 100 30 "$E_APP"
again="$(wait_pane 8 "$S176C" -E "$(footer_model_re 'gpt-5\.6-sol high \(chatgpt-codex\)')")"
dump "the second launch" "$again"
expect_has "$again" -E "$(footer_model_re 'gpt-5\.6-sol high \(chatgpt-codex\)')" "the second launch did not start on the saved level"
type_text "$S176C" "/effort"
sleep 0.3
keys "$S176C" Enter
from_file="$(wait_pane 8 "$S176C" -F "Thinking effort")"
dump "the page on the second launch" "$from_file"
expect_has "$from_file" -F "  Stub says: greater depth for complex problems" "the descriptions were not read back from config.json"
expect_has "$from_file" -E "^  off +low +medium +high ✓ +xhigh$" "the ladder was not read back from config.json"
# Give a probe that should not exist the time it would have needed.
sleep 1.5
e_lists="$(grep -c '^GET /models' "$E_LOG" 2>/dev/null || true)"
expect_eq "${e_lists:-0}" 1 "a launch whose descriptions are on file asked the listing again"
tmux kill-session -t "$S176C" 2>/dev/null
