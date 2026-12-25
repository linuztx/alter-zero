#!/usr/bin/env bash
# Phase 103 — the `/login` SIGN-IN FORK

. "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
smoke_begin

# the `/login` SIGN-IN FORK (docs/providers/copilot.md). `/login` no
# longer opens on the provider list — it asks how you sign in first, because
# GitHub Copilot is a subscription rather than a key you paste. Walk the whole
# tree in one session: the method root, down into the subscription list and
# back, down into the API-key list and back, and out. The two lists must be
# disjoint — a subscription offered a key field, or Copilot missing from the
# subscriptions, is the bug this phase exists for — and Esc must step *back*
# from either list rather than closing the flow, with only the root's Esc
# closing it. The device page itself is not driven here (it would talk to
# github.com); Phase 33 already covers `/login` opening mid-turn.
S103="${S}_loginfork"
launch "$S103" 90 30
submit "$S103" "/login"
sleep 0.5
login_root="$(tmux capture-pane -t "$S103" -p)"
echo "==== Phase 103: /login opens on the method root ===="
printf '%s\n' "$login_root"
for want in "Select login method" "Connect a model provider for all directories" \
	"Sign in with an account" "Sign in with an API key" "Sign in with a local model" "esc close"; do
	expect_has "$login_root" -F "$want" "the /login root did not show \"$want\""
done
# The root asks its question under a title, with no filter to type into, the
# highlighted answer's `❯` at the frame's inset. Every answer says whether any
# of its own is set up (the suite scrubs the key store, so none is), and under
# them stands what the highlighted one signs in to.
expect_lacks "$login_root" -F "Search by" "the /login root still opens on a filter line"
expect_has "$login_root" -E '^  ❯ 1\. Sign in with an account +◯ unconfigured$' "the root's first row is not highlighted at the inset"
expect_has "$login_root" -E '^    3\. Sign in with a local model +◯ unconfigured$' "the root's last row does not say it is unconfigured"
expect_has "$login_root" -E '^  Anthropic Console, ChatGPT Codex, ' "the root does not name the accounts under its rows"
expect_lacks "$login_root" -F "Keys are saved to" "the root opened straight onto the provider list"

# Enter on the highlighted first row opens the subscription list.
tmux send-keys -t "$S103" Enter
sleep 0.4
login_subs="$(tmux capture-pane -t "$S103" -p)"
echo "==== Phase 103: the subscription list ===="
printf '%s\n' "$login_subs"
# The list says what is being chosen and where it is saved, then shows every
# subscription by name. The rows are names and statuses, not sentences: the
# highlighted one alone is described, beside the list.
for want in "Select account" "Sign-ins are saved to" "Anthropic Console" "GitHub Copilot" "ChatGPT Codex" "Meta Muse" "xAI Grok" "enter sign in"; do
	expect_has "$login_subs" -F "$want" "the subscription list did not show \"$want\""
done
expect_eq "$(printf '%s\n' "$login_subs" | grep -cF "Sign in with your")" "1" "the highlighted account, and only it, should be described"
# Every row says whether it is reachable. The suite scrubs the key store, so
# each one must read as unconfigured — and say so, rather than leaving the
# reader to notice a missing mark.
expect_has "$login_subs" -F "◯ unconfigured" "a subscription row does not report its configured status"
# …and its title never repeats the row that opened it.
expect_lacks "$login_subs" -F "Sign in with an account" "the subscription list repeats the root's row"

# Esc steps BACK to the root, not out of the flow.
tmux send-keys -t "$S103" Escape
sleep 0.4
login_back="$(tmux capture-pane -t "$S103" -p)"
if ! printf '%s' "$login_back" | grep -qF "Sign in with an account"; then
	fail "Esc on the subscription list left the flow instead of stepping back"
	printf '%s\n' "$login_back" >&2
fi

# The digit in front of an answer picks it: the other branch, the API-key
# providers, and ONLY those.
tmux send-keys -t "$S103" 2
sleep 0.4
login_keys="$(tmux capture-pane -t "$S103" -p)"
echo "==== Phase 103: the API-key provider list ===="
printf '%s\n' "$login_keys"
# Venice is here twice on purpose — through the Agent Zero proxy and directly
# (docs/providers/venice.md) — and both rows must be offered a key field.
for want in "Select provider" "Agent Zero API" "Venice" "OpenRouter" "Keys are saved to" "esc back"; do
	expect_has "$login_keys" -F "$want" "the API-key list did not show \"$want\""
done
expect_has "$login_keys" -E '^    Meta +◯ unconfigured' "the API-key list did not show Meta as unconfigured"
expect_lacks "$login_keys" -F "GitHub Copilot" "a subscription provider was offered a key field"
expect_lacks "$login_keys" -F "Meta Muse" "the Muse subscription was offered a key field"
# Nor does a row trail its env var. The list's own subtitle names the file
# every key lands in, and the key step the variable — on the row it only
# pushed the names apart.
expect_lacks "$login_keys" -F "_API_KEY]" "a provider row still trails its env var"
expect_has "$login_keys" -F "◯ unconfigured" "a provider row does not report its configured status"
expect_lacks "$login_keys" -F "Sign in with an API key" "the provider list repeats the root's row"

# Enter on the highlighted provider opens the key step — which says where the
# key it asks for is saved, introduces the provider and links the page that
# secret is made on, read from `providers.toml` (docs/llm/llm.md). A page that
# asks for a key and says nothing about where to get one is the thing this
# replaces.
tmux send-keys -t "$S103" Enter
sleep 0.4
login_key_step="$(tmux capture-pane -t "$S103" -p)"
echo "==== Phase 103: the key step introduces its provider ===="
printf '%s\n' "$login_key_step"
for want in "Enter your Agent Zero API key" "Saved as A0_VENICE_API_KEY in" "Venice.ai" "Create a key at" "agent-zero.ai"; do
	expect_has "$login_key_step" -F "$want" "the key step did not show \"$want\""
done
# The block wraps rather than clipping: the description's own last word has to
# survive, or the sentence stops mid-thought.
expect_has "$login_key_step" -F "holders." "the key step clipped its description"
# Esc steps back to the provider list, as it always did.
tmux send-keys -t "$S103" Escape
sleep 0.3
if ! tmux capture-pane -t "$S103" -p | grep -qF "Keys are saved to"; then
	fail "Esc on the key step did not return to the provider list"
fi

# Esc back to the root, on the answer it was opened from, then Esc again
# closes the flow and the composer returns.
tmux send-keys -t "$S103" Escape
sleep 0.3
expect_has "$(tmux capture-pane -t "$S103" -p)" -E '^  ❯ 2\. Sign in with an API key ' "Esc forgot which answer the list was opened from"
tmux send-keys -t "$S103" Escape
sleep 0.4
login_closed="$(tmux capture-pane -t "$S103" -p)"
if printf '%s' "$login_closed" | grep -qF "Sign in with an account"; then
	fail "Esc on the root did not close the flow"
	printf '%s\n' "$login_closed" >&2
fi
tmux kill-session -t "$S103" 2>/dev/null
echo "==== Phase 103: the /login sign-in fork walks both halves and closes at its root ===="
