# Anthropic as a provider

Choose the credential in `/login`. Each provider has its own entry in
`/model` and `/logout`. All three use the same Messages API, model catalog
parser, streaming tools, vision, thinking modes and prompt cache.

| Provider | Login route | Stored credential |
| --- | --- | --- |
| `anthropic` | Sign in with an API key → Anthropic | Console API key |
| `anthropic_console` | Sign in with an account → Anthropic Console | Console refresh token |
| `claude_pro_max` | Sign in with an account → Claude Pro/Max | Claude.ai refresh token |

## Claude Pro/Max

**This integration is unofficial.** Anthropic's [authentication and credential
policy](https://code.claude.com/docs/en/legal-and-compliance) disallows
third-party Claude.ai sign-in. Anthropic may deny access or restrict the
account. [Pi's billing warning](https://github.com/earendil-works/pi/blob/af101c22c96c41e673428eeed7bb6e101bf0c227/packages/coding-agent/src/modes/interactive/interactive-mode.ts#L351-L352)
says that third-party use is billed per token as extra usage outside plan
limits. Check [Claude usage settings](https://claude.ai/settings/usage)
before connecting. Signing in with a subscription does not guarantee that
requests count against its included allowance.

The design follows [Pi's browser flow](https://github.com/earendil-works/pi/blob/af101c22c96c41e673428eeed7bb6e101bf0c227/packages/ai/src/auth/oauth/anthropic.ts).
The subscription has a separate OAuth client. Only its rotating refresh
token goes into the key store under `CLAUDE_PRO_MAX_REFRESH_TOKEN`. The
browser opens `https://claude.ai/oauth/authorize` with an independent random
state and an S256 PKCE challenge. The shared loopback listener prefers port
53692 for port forwarding and falls back to a free port. The browser must
reach that port. Both grants use JSON at
`https://platform.claude.com/v1/oauth/token`. Only the subscription path
uses [Pi's Claude Code request identity](https://github.com/earendil-works/pi/blob/af101c22c96c41e673428eeed7bb6e101bf0c227/packages/ai/src/api/anthropic-messages.ts),
including its leading system block. The user's system prompt follows it.
A failed sign-in or request never switches to a paid Console credential.
This flow also ignores the shared `ALTER_ZERO_API_KEY` fallback.

Review the permissions before approving. Pi's grant requests
`org:create_api_key`, `user:profile`, `user:inference`,
`user:sessions:claude_code`, `user:mcp_servers` and `user:file_upload`.
Alter Zero does not create an API key. It uses the OAuth bearer directly
for model discovery and Messages.

Using the existing Messages implementation keeps model capabilities and
cache behavior in sync with API keys. Delegating to a local Claude Code
process would give that process control of the prompt, tools and cache.
Extending the Console credential in place would conflate two billing paths
and risk overwriting a working sign-in.

## What a provider file says

```toml
[providers.anthropic]
name = "Anthropic"
wire_api = "anthropic"                 # ← a different request shape
api_key_env = "ANTHROPIC_API_KEY"

[providers.anthropic.extra_headers]
anthropic-version = "2023-06-01"

[providers.anthropic.kwargs]
api_base = "https://api.anthropic.com/v1"

[providers.anthropic_console]
name = "Anthropic Console"
auth = "anthropic_console"             # ← a sign-in, not a pasted key
wire_api = "anthropic"
description = "Sign in with your Anthropic account (billed to your API org)"
api_key_env = "ANTHROPIC_CONSOLE_REFRESH_TOKEN"

[providers.anthropic_console.extra_headers]
anthropic-version = "2023-06-01"

[providers.anthropic_console.kwargs]
api_base = "https://api.anthropic.com/v1"

[providers.claude_pro_max]
name = "Claude Pro/Max"
auth = "claude_pro_max"
wire_api = "anthropic"
description = "Unofficial Claude.ai sign-in. Anthropic may restrict access and bill extra usage per token outside plan limits."
api_key_env = "CLAUDE_PRO_MAX_REFRESH_TOKEN"

[providers.claude_pro_max.extra_headers]
anthropic-version = "2023-06-01"

[providers.claude_pro_max.kwargs]
api_base = "https://api.anthropic.com/v1"
```

`anthropic-version` is the API's own version pin and rides the *file*. The
`anthropic-beta: oauth-2025-04-20` an OAuth bearer additionally needs does
not: it belongs to the **credential** (a pasted key is refused *with* it, and
an OAuth bearer refused *without* it), so the auth seam attaches it.

## Where the credential goes

This is the one wire format whose API key is not a bearer:

| | header |
| --- | --- |
| pasted key | `x-api-key: sk-ant-…` |
| Console | `Authorization: Bearer …` + `anthropic-beta: oauth-2025-04-20` |
| Claude Pro/Max | `Authorization: Bearer …` + `anthropic-beta: claude-code-20250219,oauth-2025-04-20`, `x-app: cli` and the CLI user agent |

Sending both is refused outright, so they are alternatives rather than a
fallback pair. `auth::request_auth` decides from the **(scheme, wire format)
pair**, not either half — an Anthropic key reaching an OpenAI-compatible shim
is still a bearer, and an OpenAI key never becomes an `x-api-key`. The
`RequestAuth::headers` field already existed for exactly this shape of answer,
so no new plumbing was needed.

## The Console sign-in

The Console client has its own approval host, grant encoding and scopes.

| | value |
| --- | --- |
| client id | `41077d10-94b8-4194-be48-d251e9eb21b4` |
| authorize | `https://platform.claude.com/oauth/authorize` |
| token (both grants) | `https://api.anthropic.com/v1/oauth/token` |
| scopes | `user:profile user:inference user:developer` |
| loopback redirect | `http://localhost:{ephemeral}/callback` |
| hosted redirect | `https://platform.claude.com/oauth/code/callback?app=anthropic-cli` |

Every constant was read from Anthropic's own published CLI source
([`anthropics/anthropic-cli`, `pkg/cmd/cmd_auth.go`](https://github.com/anthropics/anthropic-cli/blob/main/pkg/cmd/cmd_auth.go)).
There is no third-party registration path for this API, so a client that signs
a user in to *their own* Anthropic account uses that public client id — the
same posture `docs/providers/chatgpt.md` documents for Codex's.

Four details are load-bearing and none of them is guessable:

1. **The two grants disagree about everything.** The code exchange is
   form-encoded and sends *no* `anthropic-beta`; the refresh is JSON and
   *requires* one. Swap either and the endpoint routes the request to a
   handler that refuses it.
2. **The hosted redirect keeps its query string.** `?app=anthropic-cli` is
   part of the registered redirect URI verbatim; an authorize call that drops
   it is refused at the authorize step, not the exchange.
3. **The port is ephemeral.** Unlike OpenAI's allow-listed 1455/1457, this
   client pins no port — so a loopback listener is essentially always
   available, and the hosted paste-a-code page is a fallback rather than a
   failure. The listener is the callback every browser sign-in shares,
   `llm::loopback` (`docs/extensions/mcp.md`): both loopback addresses, a thread and a
   read timeout per connection so a browser preconnect can't freeze the
   wait, a request without this sign-in's `state` turned away while the
   wait goes on, and a refusal ending the sign-in with Anthropic's reason.
   A code **pasted** from the hosted page may still come without a state —
   the user copied it, so nobody else could have sent it.
4. **`state` is a value of its own**, not the verifier. (Some community
   write-ups of the *other* flow reuse the verifier as `state`; doing that
   here would publish in the URL the one secret the challenge exists to keep.)

## Token lifetime and rotation

Each OAuth client has an independent access-token cache and rotation map.
Pro/Max keeps the first bearer from the code exchange in memory, so opening
`/model` after approval avoids an immediate refresh. A 401 discards the
rejected bearer and keeps the latest refresh token. If the other request
already replaced that bearer, the newer one stays cached. Both token
endpoints refuse redirects so a 307 or 308 cannot forward a grant. Decode
errors and token failures never quote the response body.

**Refresh tokens rotate.** The same fix `docs/providers/chatgpt.md` describes applies:
`claude::persist_refresh` writes the new value straight back into the `.env`
store through a path `tui::models` hands the module once at startup — only
while the store still holds this session's own chain, never over a token a
newer sign-in stored meanwhile — and an in-memory rotation map keeps the
live `ModelConfig` — which still holds the token the session started with —
refreshing successfully. Skipping either is not a crash but a forced
re-login at the next launch. And a fresh sign-in's `claude::forget` clears
the cache without waiting behind a refresh in flight, whose bearer is then
dropped rather than cached under the replaced credential, exactly as the
ChatGPT module does.

The token's cached life comes from `expires_in` (a *duration*, so a skewed
clock cannot make a token look already dead) minus a five-minute skew. For
short-lived tokens the floor is capped at half their remaining lifetime, up
to sixty seconds; an explicitly expired token is never cached. Concurrent
misses share one refresh, and all retired aliases point to the newest token.
Rotation and login share the atomic, serialized key-store updater described
in `docs/providers/chatgpt.md`, preserving other providers' credentials.

A sign-in that granted no inference scope is refused **at the sign-in**
(`scopes_allow_inference`), because the alternative is a token that
authenticates perfectly and then fails every turn with an error that says
nothing about the sign-in that caused it. An *absent* scope list passes —
absence is not evidence of a bad token.

## The wire format

`src/llm/anthropic.rs` translates in both directions between the Messages API
and the Chat Completions currency the rest of the crate uses, exactly as
`src/llm/responses.rs` does for the Responses API. Nothing above
`OpenAiClient` learns that a third format exists: the agent loop, the
transcript, the rollout and the derived context are untouched.

Six shapes differ, and each is a place a naive port breaks:

- **There is no `system` role.** The system prompt is a top-level `system`
  array of text blocks, hoisted out of `messages` entirely.
- **There is no `tool` role either.** A tool result is a `tool_result`
  *content block* inside a **user** message — and every result of one parallel
  batch must ride **one** such message, since splitting them teaches the model
  to stop calling tools in parallel. That is why `build_messages` merges
  consecutive same-role messages rather than emitting one per `ChatMessage`.
- **A tool call is a content block**, and its `input` is a JSON **object**
  where Chat Completions carries a JSON *string*.
- **An image is a `source` object**, so a `data:` URL is split back into its
  media type and payload. An `http(s)` URL becomes a `url` source; anything
  else drops the part rather than 400ing the whole turn.
- **`max_tokens` is required** — `anthropic::MAX_TOKENS` (32 000), under the
  smallest current output cap (Haiku 4.5's 64K) and roomy enough for the long
  file writes an agentic turn makes.
- **Thinking is spelled two ways** — see below.

### `temperature` is never sent

The sampling parameters were removed from every current Claude model, where
sending one is a 400 that blames the request rather than the field. The
`/settings` **Temperature** row therefore has no effect on this provider; the
row still cycles (it is a session-wide value that other providers honour), but
the Anthropic payload builder omits it unconditionally. A test pins that.

### Thinking

`ThinkingMode` already tells the two forms apart without a second lookup:

| mode | wire |
| --- | --- |
| `Off` | `thinking: {"type": "disabled"}` |
| `On` | `thinking: {"type": "enabled", "budget_tokens": 10000}` |
| `Effort(e)` | `thinking: {"type": "adaptive", "display": "summarized"}` + `output_config: {"effort": e}` |

`On` is produced *only* for a reasoner whose `/v1/models` record listed no
effort levels (`ReasoningSupport::modes`), which on this provider is exactly
the older budgeted family — so the mode that means "the model's own default"
maps onto the form that family takes, and the effort ladder maps onto the one
the current models take. The level rides `output_config`, **not** `thinking`:
inside the thinking object it is an unknown-field 400.

`display: "summarized"` is explicit and load-bearing. The current models
default it to `omitted`, which streams thinking blocks whose text is empty —
a live `● Thinking…` cell that shows a long silent pause and then nothing
(`docs/rendering/thinking-stream.md`).

### Prompt caching

Caching on this API is always explicit, so — unlike the OpenRouter path — it
needs no model-id sniff (`docs/llm/prompt-caching.md`). `apply_cache_breakpoints`
places at most three of the four allowed `cache_control` breakpoints, on the
same rule `llm::cache` uses for the chat-completions shape: the last **system**
block, the **frontier** (the last content block of the last message), and the
last block of the **user message before it**. The Pro/Max identity block
is part of the stable prefix. It takes the system breakpoint only when no
other system block follows it. Tool names and tool results keep the same
spelling and grouping for all three providers.

### The stream

`MessageAccumulator` folds the SSE stream into the crate's `StreamOutcome`.
The round is *stateful* where the Responses API's is not — a `tool_use` block
opens with its id and name on `content_block_start`, accumulates its arguments
as `input_json_delta` **partial JSON strings** over any number of frames, and
closes on `content_block_stop` — so the classifier is a fold rather than a
pure `parse_event`, and the in-flight blocks are keyed by **content-block
index**: a parallel batch interleaves them, and a single "current call" would
splice one call's arguments into another's.

Three things it gets right that are easy to get wrong:

- **Usage is summed, not read.** Anthropic reports `input_tokens` as the
  *uncached remainder*; the prompt's real size is that plus
  `cache_read_input_tokens` plus `cache_creation_input_tokens`. Reading the
  single field makes a well-cached session report a few dozen tokens against a
  1M window.
- **`message_delta`'s counters are cumulative** — and it repeats the input
  side too (verified live:
  `{"input_tokens":10,"cache_creation_input_tokens":7998,"cache_read_input_tokens":0,"output_tokens":5}`),
  so the merge is **monotonic per counter**: a later frame can only report
  more, and one that omits a counter leaves what an earlier frame said. That
  is what keeps a delta naming the remainder *without* the cache keys (the
  older documented shape) from zeroing the cached share and shrinking the
  whole-prompt `input` to the remainder on the receipt and the gauge.
- **A refusal is an HTTP 200.** `stop_reason: "refusal"` with nothing streamed
  fails the turn with a reason; after text has streamed the partial *is* the
  answer and the turn ends normally. A recap is none either way
  (`docs/slash-commands/recap.md`).

## Model metadata

Each provider fetches its own listing with its own credential. A refused
or empty Pro/Max catalog produces an account-specific error. The picker
can still show previously cached rows for that provider
(`docs/llm/model-cache.md`). The listing answers three capability questions
without a hardcoded table.

| `ModelEntry` field | `/v1/models` record |
| --- | --- |
| `context` | `max_input_tokens` |
| `vision` | `capabilities.image_input.supported` |
| `reasoning` | `capabilities.thinking` + `capabilities.effort` |

Three traps the sniffs are written around:

- **The window is `max_input_tokens`.** There is no `context_length` and no
  `context_window` on this list, and the `max_tokens` sitting beside it is the
  *output* cap — reading the wrong one gauges a 1M window against 128K.
- **The tree is told by its leaves, not its keys.** Other listings send a
  `capabilities` object too: Copilot's has neither key, but a gateway's flat
  object of booleans does — OmniRoute's `"thinking": true` beside
  `"vision": true` (`docs/providers/user-providers.md`). So a record is Anthropic's only
  when its `image_input` or `thinking` is a `{"supported": bool}` leaf
  (`models::anthropic_capabilities`). Matching the key alone read that `true`
  as unsupported and the absent `image_input` as a model that cannot see:
  every model behind the gateway refused pictures and offered no Ctrl+T.
- **The default page is 20.** `models_url` asks for `limit=1000` (the
  endpoint's own maximum, comfortably one page); without it the catalog
  silently truncates to whichever models sort first, with no error anywhere.
  That page size keys on the **wire format**, not the auth scheme, because the
  pasted-key provider is an ordinary `AuthScheme::ApiKey`.

`capabilities.effort` is the **Ctrl+T ladder itself** — a per-model list of
which rungs the model accepts — making Anthropic the third provider to name
one natively, after Copilot's `supports.reasoning_effort` and the ChatGPT
backend's `supported_reasoning_levels` (`docs/llm/reasoning.md`). A record with
`thinking.supported` but no effort levels is an on/off-only reasoner, which is
the same shape Venice's models already had.

The **`Off` rung is gated too**, on `thinking.types.disabled.supported`: the
models whose thinking is always on answer `{"type": "disabled"}` with a 400,
and Ctrl+T must not be able to reach a mode that fails every request. Where
the record doesn't name the leaf the permissive answer stands, so nothing
changes for a model that simply doesn't say.

## Errors worth explaining

`claude::auth_advice` rewrites the refusals a user can act on, and the point
is that they need *different* answers — "sign in again" is wrong for three of
the four:

| what happened | what it says |
| --- | --- |
| `OAuth authentication is currently not supported` | sign in again, **or use an API key** — retrying cannot fix a policy block |
| 401 / `invalid_grant` / `invalid_token` | run `/login` and sign in again |
| 403 / `permission_error` | check the account's API access — a scope, not an expiry |
| `enforced_spend_limit_reached` | raise the limit in the Console, or switch provider |
| 429 | rate-limited; wait or switch provider |

The pasted-key provider gets the same mapping, minus the sign-in-shaped
advice, since the module tells the cases apart by status and code rather than
by which provider asked.

For Pro/Max the model picker and the chat client both direct permission
and spending errors to the Claude account. The `/usage` page links to
Claude usage settings without inferring a plan balance from API tokens.

## Environment

| variable | effect |
| --- | --- |
| `ANTHROPIC_API_KEY` | the pasted key (also read from the `.env` store) |
| `ANTHROPIC_CONSOLE_REFRESH_TOKEN` | Console refresh token |
| `CLAUDE_PRO_MAX_REFRESH_TOKEN` | Claude.ai refresh token |

All three resolve the ordinary way (`docs/llm/llm.md`): a real process environment
variable wins over the `.env` store. Claude Pro/Max requires its own
refresh-token variable. A generic `ALTER_ZERO_API_KEY` cannot opt the user
into this sign-in or its extra charges.
