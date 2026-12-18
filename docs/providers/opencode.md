# OpenCode Go

Select **OpenCode Go** under `/login` → **Sign in with an API key**.
Use a [Console key](https://opencode.ai/console) from a workspace with
[Go](https://opencode.ai/docs/console/go). The key is stored as
`OPENCODE_API_KEY`, the variable OpenCode reads. The provider ID is
`opencode-go`. Select a model in `/model` or pass its bare ID in
`ALTER_ZERO_MODEL` with `ALTER_ZERO_PROVIDER=opencode-go`.
Service account keys need **Models → Read** to list models. A successful
listing alone doesn't confirm that the workspace has an active subscription.

## Finding free models

Type `free` in `/model` and look for the `[opencode-go]` tag. The picker
searches the model ID and the display name. When the catalog reports zero
for both text input and output, the display name includes **Free** even
if the ID has no such suffix. The ID used for requests and saved selections
stays exactly as listed.

The label describes the last fetched prices. Use Ctrl+R to refresh the
catalog and check the workspace's current terms before sending code.
Availability varies by plan, region and privacy settings. Some free models
train on requests. A Go key is still required. OpenCode restricts its
separate [free tier](https://opencode.ai/docs/console/harnesses) to its
own client and returns HTTP 403 to other clients.

## One provider, two paths

The shipped block in `providers.toml` uses the existing API key flow and
Chat Completions client. Both requests carry the Console key as a bearer.

| Request | Path on `https://opencode.ai` |
| --- | --- |
| List the workspace's Go models | `GET /inference/go/v1/models` |
| Stream a reply or tool call | `POST /inference/go/openai/v1/chat/completions` |

Console translates Chat Completions to each Go text model's native API.
The [catalog](https://opencode.ai/docs/console/api/models) can list other
protocols beside those models. The client uses the configured base for
every request so a record cannot redirect the key. It identifies itself
as `alter-zero/<version>` and sends the session's cache key in
`x-opencode-session` to keep routing stable across rounds and side requests
(`docs/llm/prompt-caching.md`). The app supplies this automatically. Library
callers should set `Selection::cache_key` once per conversation.

`src/llm/models.rs` reads one record at a time. It skips deprecated and
non-chat entries and accepts the ID-only rows Console serves when detailed
metadata is unavailable. The smaller positive input or context limit drives
the gauge. Input modalities tell the client whether to send pictures.
The reasoning levels advertised in the listing drive Ctrl+T and
`/effort` through the top-level `reasoning_effort` field.

## Tool follow-ups

Some Go models require `reasoning_content` when the client sends an
assistant tool call back with its results. The Chat Completions client
echoes the streamed reasoning on that assistant message. When a model
sends structured `reasoning_details`, it replays those records in arrival
order, preserving signatures and opaque data. If both forms arrive, a
`reasoning.*` record takes precedence over the scalar. A separate summary
leaves the scalar in place. Reconstructed assistant messages without an
original value carry an empty string in `reasoning_content`. These fields
are specific to Go and never appear on user or tool messages.

The echo shares the tool call's lifetime in the active request and counts
toward the retained prefix's 8 MiB limit. A stream of structured records
over that budget is discarded in full to avoid replaying a partial signature.
Rebuilding context from a rollout doesn't copy the displayed thoughts into
the request. See `docs/llm/prompt-caching.md` and
`docs/rendering/thinking-stream.md`.
