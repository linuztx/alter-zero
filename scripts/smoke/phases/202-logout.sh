#!/usr/bin/env bash
# Phase 202 — /logout removes one saved sign-in and detaches its live model
#
# An idle real backend with a loopback address and a second, unused OAuth
# sign-in. The row the model runs on says "in use", and its question warns
# of the switch to the offline demo, which then records the conversation as
# its own. No service or account is needed. See
# docs/providers/logout.md.

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

session="${S}_logout"
store="$SMOKE_TMP/credentials"
providers="$SMOKE_TMP/providers.toml"
cat >"$providers" <<'TOML'
[providers.stub]
name = "Demo provider"
api_key_env = "DEMO_API_KEY"
[providers.stub.kwargs]
api_base = "http://127.0.0.1:1/v1"

[providers.chatgpt_codex]
name = "ChatGPT Codex"
auth = "chatgpt_codex"
api_key_env = "CHATGPT_CODEX_REFRESH_TOKEN"
wire_api = "responses"
[providers.chatgpt_codex.kwargs]
api_base = "http://127.0.0.1:1/v1"
TOML
cat >"$store" <<'ENV'
# keep this
export DEMO_API_KEY="private-key"
DEMO_API_KEY=older-key
OPENAI_CHATGPT_REFRESH_TOKEN=private-token
UNRELATED=keep
ENV
launch "$session" 82 26 "env ALTER_ZERO_ENV_FILE=$store ALTER_ZERO_PROVIDERS_FILE=$providers ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model $APP"
wait_for 5 "$session" -F "◆ stub-model" || fail "saved key did not activate the model"
submit "$session" /logout
page="$(wait_pane 5 "$session" -E 'Demo provider +API key')"
dump "saved credentials" "$page"
expect_has "$page" -E 'Demo provider +API key' "missing saved API key"
expect_has "$page" -E 'ChatGPT Codex +OAuth' "missing legacy OAuth sign-in"
expect_has "$page" -F "Search by name or variable" "the search line suggests nothing"
expect_has "$page" -F "Saved as OPENAI_CHATGPT_REFRESH_TOKEN" "the highlighted sign-in does not say where it is saved"
expect_has "$page" -E 'Demo provider +API key · in use' "the session's key is not marked in use"
expect_lacks "$page" -F "OAuth · in use" "an unused sign-in is marked in use"
expect_lacks "$page" -E 'private-|older-key|UNRELATED' "the picker leaked a value or unrelated entry"

type_text "$session" chatgpt
wait_for 5 "$session" -F "(1/1)" || fail "search did not narrow the list"
keys "$session" Enter
confirm="$(wait_pane 5 "$session" -F "Sign out of ChatGPT Codex?")"
dump "confirm OAuth sign-out" "$confirm"
expect_has "$confirm" -F "❯ 1. Cancel" "confirmation did not default to cancel"
expect_lacks "$confirm" -F "private-token" "confirmation exposed the token"
expect_lacks "$confirm" -F "offline demo" "warned of a switch an unused sign-in cannot cause"
keys "$session" Enter
wait_for 5 "$session" -F "❯ chatgpt" || fail "cancel lost the search"
expect_file_has "$store" -F "private-token" "cancel removed the token"

# A refresh in another session created the new spelling after this picker
# opened. The old confirmation cannot remove the new credential.
keys "$session" Enter
wait_for 5 "$session" -F "Sign out of ChatGPT Codex?" || fail "could not reopen confirmation"
printf 'CHATGPT_CODEX_REFRESH_TOKEN=private-rotated\n' >>"$store"
keys "$session" 2
wait_for 5 "$session" -F "Sign-in changed" || fail "accepted a stale confirmation"
expect_file_has "$store" -F "private-rotated" "removed the new sign-in"
submit "$session" /logout
wait_for 5 "$session" -F "→ ChatGPT Codex" || fail "replacement sign-in missing"
keys "$session" Enter Down Enter
wait_for 5 "$session" -F "Signed out of ChatGPT Codex" || fail "no OAuth confirmation"
expect_lacks "$(cat "$store")" -F "REFRESH_TOKEN" "a token survived"
expect_has "$(pane "$session")" -F "◆ stub-model" "signing out of another provider dropped the model"

submit "$session" /logout
wait_for 5 "$session" -F "→ Demo provider" || fail "remaining provider missing"
keys "$session" Enter
active_confirm="$(wait_pane 5 "$session" -F "Sign out of Demo provider?")"
dump "confirm the key in use" "$active_confirm"
expect_has "$active_confirm" -F "so it switches to the offline demo" "no warning before dropping the model"
keys "$session" 2
done_page="$(wait_pane 5 "$session" -F "◆ dummy_model_name")"
dump "active key removed" "$done_page"
expect_has "$done_page" -F "Signed out of Demo provider" "no active sign-out confirmation"
expect_eq "$(cat "$store")" $'# keep this\nUNRELATED=keep' "wrong variables removed"

# The conversation that starts on the demo is recorded as the demo's, so a
# resume never tries to bring back the provider signed out of.
submit "$session" "table demo"
wait_summaries 20 "$session" 1 >/dev/null || fail "the demo did not answer after sign-out"
rollout="$(find "$SMOKE_SESSIONS" -type f -name 'rollout-*.jsonl' | head -1)"
[ -n "$rollout" ] || fail "the first message after sign-out recorded no rollout"
dump "rollout head after sign-out" "$(head -2 "$rollout" | cut -c1-240)"
expect_has "$(head -1 "$rollout")" -F '"model":"dummy_model_name"' "the rollout's meta names the signed-out model"
expect_lacks "$(grep -F '"type":"model"' "$rollout" || true)" -F '"provider":"stub"' "the rollout recorded the signed-out provider"
submit "$session" /logout
wait_for 5 "$session" -F "No saved sign-ins" || fail "empty picker did not show guidance"
submit "$session" /model
model_page="$(wait_pane 4 "$session" -F "No provider set up yet")"
dump "model picker after sign-out" "$model_page"
expect_has "$model_page" -F "No provider set up yet" "model picker still sees removed credentials"

# A shell override survives the edit. Its row stays, explains how to sign
# out, and can no longer offer removal. Never print either credential.
shell_session="${S}_exported"
printf 'DEMO_API_KEY=private-file\n' >"$store"
launch "$shell_session" 76 20 "env ALTER_ZERO_ENV_FILE=$store ALTER_ZERO_PROVIDERS_FILE=$providers DEMO_API_KEY=private-export ALTER_ZERO_PROVIDER=stub ALTER_ZERO_MODEL=stub-model $APP"
submit "$shell_session" /logout
# Beside the row, where the warning wraps before the variable it names.
overriding="$(wait_pane 5 "$shell_session" -F "Your shell still supplies")"
dump "a saved key the shell overrides" "$overriding"
expect_has "$overriding" -E 'Demo provider +API key · in use +Demo provider$' "the shell-backed row is not described beside it"
expect_has "$overriding" -E '^ +DEMO_API_KEY\.$' "missing override warning"
keys "$shell_session" Enter
overridden="$(wait_pane 5 "$shell_session" -F "Sign out of Demo provider?")"
dump "confirm with shell override" "$overridden"
expect_has "$overridden" -F "Your shell still supplies" "confirmation hid shell override"
expect_lacks "$overridden" -F "offline demo" "warned of a switch the shell copy prevents"
expect_lacks "$overridden" -F "private-" "confirmation leaked a credential"
keys "$shell_session" 2
wait_for 5 "$shell_session" -F "Removed saved copy" || fail "did not explain shell override"
expect_has "$(pane "$shell_session")" -F "◆ stub-model" "lost the shell-backed model"
expect_eq "$(cat "$store")" "" "saved key survived"
submit "$shell_session" /logout
exported="$(wait_pane 5 "$shell_session" -E 'Demo provider +shell')"
dump "shell-only sign-in" "$exported"
expect_has "$exported" -F "unset DEMO_API_KEY" "missing shell-only instructions"
expect_lacks "$exported" -F "private-" "picker exposed the shell key"
keys "$shell_session" Enter
wait_for 5 "$shell_session" -F "Unset DEMO_API_KEY in your shell" || fail "shell-only provider offered removal"
