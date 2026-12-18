# OpenCode Go as a provider

[OpenCode Go](https://opencode.ai/docs/console/go/) is OpenCode's
subscription to tested open coding models: GLM, Kimi, DeepSeek, Qwen,
MiniMax, MiMo and others. It costs $10 a month for Go, $40 for Go Plus, or
$20 per member for Go Teams. `/login` → **Sign in with an API key** →
**OpenCode Go** takes a key created in the [OpenCode
Console](https://opencode.ai/console) (account menu → **API keys**).
OpenCode's own client keeps the same key in `OPENCODE_API_KEY`, and so does
this one, so a key already exported for `opencode` works here too.

| provider id | chats at | lists from | credential |
| --- | --- | --- | --- |
| `opencode_go` (**OpenCode Go**) | `https://opencode.ai/inference/go/openai/v1` | `https://opencode.ai/inference/go/v1` | a Console key (`OPENCODE_API_KEY`) whose workspace has a Go subscription |

## The free models

Go's catalog includes models priced at $0, such as `beam-contributor`,
`iceman-contributor-free` and `subq-savant-1.4-free`. They are listed in
`/model` beside the paid ones, take the same key, and keep working after
the plan's 5-hour, weekly or monthly limit is reached. Which models are
free changes as OpenCode rotates them, so check `/model` for the current
list.

Some free models are free in exchange for training on your prompts, and
some are available only in certain regions. Go's docs say which
([Privacy](https://opencode.ai/docs/console/go/#privacy)).

OpenCode's separate **keyless** free tier, the `big-pickle` and `*-free`
models of its pay-as-you-go catalog, is not reachable here. OpenCode's docs
reserve that tier for OpenCode itself: *"Free-tier chat models are only
available from within OpenCode; other clients receive HTTP 403, even with
an API key."* Alter Zero does not pretend to be OpenCode, so it does not
offer those models.

## What the provider file says

```toml
[providers.opencode_go]
name = "OpenCode Go"
api_key_url = "https://opencode.ai/console"
api_key_env = "OPENCODE_API_KEY"
api_model_base = "https://opencode.ai/inference/go/v1"
reasoning_param = "reasoning_effort"
session_header = "x-opencode-session"
drop_params = ["prompt_cache_key"]

[providers.opencode_go.extra_headers]
User-Agent = "alter-zero"

[providers.opencode_go.kwargs]
api_base = "https://opencode.ai/inference/go/openai/v1"
```

- **One wire for every model.** Go's catalog names each model's native API
  (`recommended_api`): chat completions for most open models, Anthropic
  Messages for Qwen, MiniMax M3 and Claude Haiku, OpenAI Responses for the
  GPT, Grok and Muse models. Go also *"translates"* every text model to
  every API, so the chat-completions route reaches all of them, and the
  provider needs no per-model wire.
- **`session_header` and the `User-Agent`.** Go is offered to coding agents
  other than OpenCode on two conditions
  ([Where can I use it?](https://opencode.ai/docs/console/go/#where-can-i-use-it)):
  - The client names itself with its own `User-Agent`.
  - It sends a stable session id in `x-opencode-session` for each
    conversation, which Go routes and caches on.

  A request without that header is refused with `400 MissingSessionID`.
  `session_header` makes every chat request carry the session's cache key
  there (`ModelConfig::session_headers`). That key is the same one other
  providers receive as `prompt_cache_key` (`docs/llm/prompt-caching.md`).
  The listing is public and goes without a session id.
- **`drop_params = ["prompt_cache_key"]`.** The header does the body
  field's job, and OpenCode's own client never sends that field, so it is
  removed from the request body.
- **`reasoning_param = "reasoning_effort"`.** The thinking level rides as
  OpenAI's top-level `reasoning_effort` string, as OpenCode's own client
  sends it on this route. Off is sent as `none`, and only to a model whose
  record lists `none`.

## The catalog

`/inference/go/v1/models` answers with models.dev v2 records (`type`,
`limit`, `modalities`, `capabilities`, `cost`, `api`). `models::parse_models`
recognizes a record by its `limit` object beside a `modalities.input` list
(`is_models_dev_record`). Every other provider's sniffs are skipped for such
a record.

- **Only chat models are offered.** A record whose `type` is not `chat`,
  such as a `decision` model (Jev, the decision models) or an `embedding`
  model, has no chat surface and is left out.
- **The window** is `limit.input` where the record names one, since that is
  the prompt size the API enforces (GPT-6 Luna: 922k of a 1.05M window).
  Otherwise it is `limit.context`.
- **Image input** is any `image/*` MIME type in `modalities.input`, or a bare
  `image`.
- **The Ctrl+T ladder** is `capabilities.reasoning.effort`, the exact levels
  the model takes (Kimi K3 lists only `max`). A listed `none` is the off
  switch. A reasoner that lists no level (MiMo, MiniMax M3) offers no
  Ctrl+T, because any level sent to it would be one it never listed.

## Errors

Go's refusals pass through as Go words them:

| status | error type | meaning |
| --- | --- | --- |
| 401 | | no key, or one Go doesn't recognize |
| 403 | `EntitlementError` | the key's workspace has no active Go subscription |
| 429 | `GoUsageLimitError` | a 5-hour, weekly or monthly limit was reached; the free models still work |

## Testing

| What | Where |
| --- | --- |
| The shipped block, base and key variable | `the_builtin_file_ships_opencode_go_on_its_chat_completions_route` (`src/llm/config.rs`) |
| The session header resolved from the selection | `a_session_header_carries_the_sessions_cache_key` (`src/llm/config.rs`) |
| The header on a real request | `a_chat_request_carries_the_session_header_its_provider_names` (`src/llm/openai.rs`) |
| The catalog parse | `opencode_go_s_catalog_*` (`src/llm/models.rs`), over trimmed live records |
